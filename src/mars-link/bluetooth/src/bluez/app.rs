use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs;
use std::os::fd::AsRawFd;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mars_link_pointer::report::KeyboardReport;
use mars_link_pointer::report::MouseReport;
use rustix::net::AddressFamily;
use rustix::net::SocketFlags;
use rustix::net::SocketType;
use tokio::io::Interest;
use tokio::io::unix::AsyncFd;
use zbus::Connection;
use zbus::interface;
use zbus::zvariant;
use zbus::zvariant::ObjectPath;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;
use zbus::zvariant::Value;

use crate::bluez::APP_PATH;
use crate::bluez::BLUEZ;
use crate::bluez::BluezError;
use crate::bluez::DEVICE;
use crate::bluez::GATT_MANAGER;
use crate::bluez::tolerate_repeats;
use crate::gatt;
use crate::gatt::Content;
use crate::gatt::ReportKind;
use crate::shared::DeviceSeen;
use crate::shared::Shared;

const SETTLE_AFTER_HANG_UP: Duration = Duration::from_millis(500);
const SMALLEST_MTU: u16 = 23;
const FULL_BATTERY_PERCENT: u8 = 100;
const POWER_SUPPLIES: &str = "/sys/class/power_supply";
const BATTERY: &str = "Battery";
const OF_A_DEVICE: &str = "Device";

type Options = HashMap<String, OwnedValue>;
type Interfaces = BTreeMap<String, BTreeMap<String, OwnedValue>>;

fn owned<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
    OwnedValue::try_from(value.into()).expect("plain values hold no file descriptors")
}

fn service_path(service: usize) -> String {
    format!("{APP_PATH}/service{service}")
}

fn characteristic_path(service: usize, characteristic: usize) -> String {
    format!("{}/char{characteristic}", service_path(service))
}

fn descriptor_path(service: usize, characteristic: usize, descriptor: usize) -> String {
    format!(
        "{}/desc{descriptor}",
        characteristic_path(service, characteristic)
    )
}

fn object_path(path: &str) -> ObjectPath<'static> {
    ObjectPath::try_from(path.to_owned()).expect("the app's paths are valid")
}

#[must_use]
pub(crate) fn report_path(kind: ReportKind) -> String {
    for (service_at, service) in gatt::database().iter().enumerate() {
        for (at, characteristic) in service.characteristics.iter().enumerate() {
            if characteristic.content == Content::Report(kind) {
                return characteristic_path(service_at, at);
            }
        }
    }
    unreachable!("the database has both reports")
}

pub(crate) fn managed_objects() -> BTreeMap<ObjectPath<'static>, Interfaces> {
    let mut objects = BTreeMap::new();
    for (service_at, service) in gatt::database().into_iter().enumerate() {
        let service_path = service_path(service_at);
        let properties = BTreeMap::from([
            ("UUID".to_owned(), owned(service.uuid)),
            ("Primary".to_owned(), owned(true)),
            ("Handle".to_owned(), owned(service.handle)),
        ]);
        objects.insert(
            object_path(&service_path),
            BTreeMap::from([("org.bluez.GattService1".to_owned(), properties)]),
        );
        for (at, characteristic) in service.characteristics.into_iter().enumerate() {
            let path = characteristic_path(service_at, at);
            let mut properties = BTreeMap::from([
                ("UUID".to_owned(), owned(characteristic.uuid.clone())),
                ("Service".to_owned(), owned(object_path(&service_path))),
                ("Flags".to_owned(), owned(characteristic.flags.to_vec())),
                ("Handle".to_owned(), owned(characteristic.handle)),
            ]);
            if characteristic.notifies() {
                properties.insert("NotifyAcquired".to_owned(), owned(false));
            }
            for (descriptor_at, descriptor) in characteristic.descriptors.iter().enumerate() {
                let descriptor_properties = BTreeMap::from([
                    ("UUID".to_owned(), owned(descriptor.uuid.clone())),
                    ("Characteristic".to_owned(), owned(object_path(&path))),
                    ("Flags".to_owned(), owned(descriptor.flags.to_vec())),
                    ("Handle".to_owned(), owned(descriptor.handle)),
                ]);
                objects.insert(
                    object_path(&descriptor_path(service_at, at, descriptor_at)),
                    BTreeMap::from([(
                        "org.bluez.GattDescriptor1".to_owned(),
                        descriptor_properties,
                    )]),
                );
            }
            objects.insert(
                object_path(&path),
                BTreeMap::from([("org.bluez.GattCharacteristic1".to_owned(), properties)]),
            );
        }
    }
    objects
}

struct Manager;

#[expect(
    clippy::unused_self,
    reason = "the objects are the same every time, so nothing is read from self"
)]
#[interface(name = "org.freedesktop.DBus.ObjectManager")]
impl Manager {
    fn get_managed_objects(&self) -> BTreeMap<ObjectPath<'static>, Interfaces> {
        managed_objects()
    }
}

struct ServiceObject {
    uuid: String,
    handle: u16,
}

#[expect(
    clippy::unused_self,
    reason = "BlueZ reads these as properties of the object, so they are methods on it"
)]
#[interface(name = "org.bluez.GattService1")]
impl ServiceObject {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.uuid.clone()
    }

    #[zbus(property)]
    fn primary(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn handle(&self) -> u16 {
        self.handle
    }
}

pub(crate) struct CharacteristicObject {
    characteristic: gatt::Characteristic,
    service: OwnedObjectPath,
    value: Vec<u8>,
    shared: Arc<Shared>,
}

impl CharacteristicObject {
    pub(crate) fn set_value(&mut self, value: Vec<u8>) {
        self.value = value;
    }
}

#[interface(name = "org.bluez.GattCharacteristic1")]
impl CharacteristicObject {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands method arguments over by value"
    )]
    fn read_value(&self, options: Options) -> Result<Vec<u8>, BluezError> {
        let whole = match &self.characteristic.content {
            Content::Fixed(bytes) => bytes.clone(),
            Content::Report(ReportKind::Mouse) => MouseReport::default().bytes().to_vec(),
            Content::Report(ReportKind::Keyboard) => KeyboardReport::default().bytes().to_vec(),
            Content::BatteryLevel => vec![battery_percent(Path::new(POWER_SUPPLIES))],
            Content::ControlPoint | Content::Claim => {
                return Err(BluezError::NotPermitted("write only".into()));
            }
        };
        let offset = options
            .get("offset")
            .and_then(|value| u16::try_from(value).ok())
            .map_or(0, usize::from);
        whole
            .get(offset..)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| BluezError::InvalidOffset(format!("{offset}")))
    }

    async fn write_value(
        &self,
        #[zbus(connection)] system: &Connection,
        value: Vec<u8>,
        options: Options,
    ) -> Result<(), BluezError> {
        match self.characteristic.content {
            Content::ControlPoint => Ok(()),
            Content::Claim => {
                let path = device_option(&options)?;
                let address = address_for(system, &self.shared, &path).await?;
                claim(&self.shared, &path, &address, &value)
            }
            _ => Err(BluezError::NotPermitted("read only".into())),
        }
    }

    async fn acquire_notify(
        &self,
        #[zbus(connection)] system: &Connection,
        options: Options,
    ) -> Result<(zvariant::OwnedFd, u16), BluezError> {
        let Content::Report(kind) = self.characteristic.content else {
            return Err(BluezError::NotSupported(
                "this characteristic doesn't notify".into(),
            ));
        };
        let path = device_option(&options)?;
        let address = address_for(system, &self.shared, &path).await?;
        let mtu = options
            .get("mtu")
            .and_then(|value| u16::try_from(value).ok())
            .unwrap_or(SMALLEST_MTU);
        let (ours, theirs) = rustix::net::socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )
        .map_err(|error| BluezError::Failed(error.to_string()))?;
        rustix::io::ioctl_fionbio(&ours, true)
            .map_err(|error| BluezError::Failed(error.to_string()))?;
        let ours = Arc::new(ours);
        // SAFETY: the AsyncFd holds its own Arc of the socket, so the fd stays open and the same.
        let watched =
            unsafe { AsyncFd::register_with_interest(Arc::clone(&ours), Interest::READABLE) }
                .map_err(|error| BluezError::Failed(error.to_string()))?;
        {
            let mut hub = self.shared.hub();
            hub.routes.subscribed(&address, kind);
            hub.sockets
                .insert((address.clone(), kind), Arc::clone(&ours));
            self.shared.changed(&hub);
        }
        log::info!("Bluetooth {kind:?} reports subscribed");
        log::debug!("Bluetooth {kind:?} reports subscribed by {address}");
        tokio::spawn(watch_hang_up(
            Arc::clone(&self.shared),
            address,
            kind,
            watched,
        ));
        Ok((zvariant::OwnedFd::from(theirs), mtu))
    }

    #[expect(
        clippy::unused_self,
        reason = "BlueZ falls back to StartNotify; the reports go by AcquireNotify's socket"
    )]
    fn start_notify(&self) {}

    #[expect(clippy::unused_self, reason = "the socket's hang-up is what counts")]
    fn stop_notify(&self) {}

    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.characteristic.uuid.clone()
    }

    #[zbus(property)]
    fn service(&self) -> OwnedObjectPath {
        self.service.clone()
    }

    #[zbus(property)]
    fn flags(&self) -> Vec<String> {
        self.characteristic
            .flags
            .iter()
            .map(|flag| (*flag).to_owned())
            .collect()
    }

    #[zbus(property)]
    fn handle(&self) -> u16 {
        self.characteristic.handle
    }

    #[zbus(property)]
    fn value(&self) -> Vec<u8> {
        self.value.clone()
    }
}

struct DescriptorObject {
    descriptor: gatt::Descriptor,
    characteristic: OwnedObjectPath,
}

#[interface(name = "org.bluez.GattDescriptor1")]
impl DescriptorObject {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands method arguments over by value"
    )]
    fn read_value(&self, options: Options) -> Result<Vec<u8>, BluezError> {
        let offset = options
            .get("offset")
            .and_then(|value| u16::try_from(value).ok())
            .map_or(0, usize::from);
        self.descriptor
            .value
            .get(offset..)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| BluezError::InvalidOffset(format!("{offset}")))
    }

    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.descriptor.uuid.clone()
    }

    #[zbus(property)]
    fn characteristic(&self) -> OwnedObjectPath {
        self.characteristic.clone()
    }

    #[zbus(property)]
    fn flags(&self) -> Vec<String> {
        self.descriptor
            .flags
            .iter()
            .map(|flag| (*flag).to_owned())
            .collect()
    }

    #[zbus(property)]
    fn handle(&self) -> u16 {
        self.descriptor.handle
    }
}

fn device_option(options: &Options) -> Result<String, BluezError> {
    options
        .get("device")
        .and_then(|value| match &**value {
            Value::ObjectPath(path) => Some(path.to_string()),
            _ => None,
        })
        .ok_or_else(|| BluezError::Failed("no device given".into()))
}

pub(crate) async fn address_for(
    system: &Connection,
    shared: &Shared,
    path: &str,
) -> Result<String, BluezError> {
    if let Some(address) = shared.hub().address_of_path(path) {
        return Ok(address);
    }
    let properties = zbus::fdo::PropertiesProxy::builder(system)
        .destination(BLUEZ)?
        .path(path.to_owned())?
        .build()
        .await?
        .get_all(zbus::names::InterfaceName::from_static_str_unchecked(
            DEVICE,
        ))
        .await
        .map_err(|error| BluezError::Failed(error.to_string()))?;
    let seen = crate::bluez::device_seen(&properties, None);
    if seen.address.is_empty() {
        return Err(BluezError::Failed("the device has no address".into()));
    }
    let address = seen.address.clone();
    let mut hub = shared.hub();
    let seen = DeviceSeen {
        connected: true,
        ..seen
    };
    hub.device_changed(path, seen);
    Ok(address)
}

fn claim(shared: &Shared, path: &str, address: &str, token: &[u8]) -> Result<(), BluezError> {
    let mut hub = shared.hub();
    let Some(device) = hub.saved.device_with_token(token).map(str::to_owned) else {
        log::warn!("a Bluetooth device claimed to be a linked one with a wrong token");
        return Err(BluezError::NotAuthorized("unknown".into()));
    };
    let known = hub.routes.owner_of(address) == Some(device.as_str());
    hub.routes.own(address, &device);
    let settled = hub.claim_settled(path);
    if !known || settled {
        log::info!("{device} claimed its Bluetooth bond");
        log::debug!("{device} is the Bluetooth device {address}");
        shared.save(&mut hub);
    }
    shared.changed(&hub);
    Ok(())
}

async fn watch_hang_up(
    shared: Arc<Shared>,
    address: String,
    kind: ReportKind,
    watched: AsyncFd<Arc<OwnedFd>>,
) {
    let mut buffer = [0u8; 8];
    loop {
        let Ok(mut ready) = watched.readable().await else {
            break;
        };
        match rustix::io::read(watched.get_ref().as_ref(), &mut buffer) {
            Ok(0) => break,
            Ok(_) => {}
            Err(rustix::io::Errno::AGAIN) => ready.clear_ready(),
            Err(_) => break,
        }
    }
    tokio::time::sleep(SETTLE_AFTER_HANG_UP).await;
    let mut hub = shared.hub();
    let ours = watched.get_ref();
    let current = hub
        .sockets
        .get(&(address.clone(), kind))
        .is_some_and(|socket| Arc::ptr_eq(socket, ours));
    if !current {
        return;
    }
    hub.sockets.remove(&(address.clone(), kind));
    hub.routes.closed(&address, kind);
    log::info!("Bluetooth {kind:?} reports ended (fd {})", ours.as_raw_fd());
    log::debug!("Bluetooth {kind:?} reports from {address} ended");
    shared.changed(&hub);
}

fn battery_percent(supplies: &Path) -> u8 {
    let Ok(supplies) = fs::read_dir(supplies) else {
        return FULL_BATTERY_PERCENT;
    };
    supplies
        .flatten()
        .filter(|supply| {
            let is = |attribute: &str, value: &str| {
                fs::read_to_string(supply.path().join(attribute))
                    .is_ok_and(|text| text.trim() == value)
            };
            is("type", BATTERY) && !is("scope", OF_A_DEVICE)
        })
        .find_map(|supply| {
            fs::read_to_string(supply.path().join("capacity"))
                .ok()?
                .trim()
                .parse::<u8>()
                .ok()
        })
        .map_or(FULL_BATTERY_PERCENT, |percent| {
            percent.min(FULL_BATTERY_PERCENT)
        })
}

pub(crate) async fn export(system: &Connection, shared: &Arc<Shared>) -> zbus::Result<()> {
    let server = system.object_server();
    for (service_at, service) in gatt::database().into_iter().enumerate() {
        let path = service_path(service_at);
        let service_object = OwnedObjectPath::from(object_path(&path));
        for (at, characteristic) in service.characteristics.iter().enumerate() {
            let characteristic_at = characteristic_path(service_at, at);
            for (descriptor_at, descriptor) in characteristic.descriptors.iter().enumerate() {
                let descriptor_object = DescriptorObject {
                    descriptor: descriptor.clone(),
                    characteristic: OwnedObjectPath::from(object_path(&characteristic_at)),
                };
                server
                    .at(
                        descriptor_path(service_at, at, descriptor_at),
                        descriptor_object,
                    )
                    .await?;
            }
            let object = CharacteristicObject {
                characteristic: characteristic.clone(),
                service: service_object.clone(),
                value: Vec::new(),
                shared: Arc::clone(shared),
            };
            server.at(characteristic_at, object).await?;
        }
        let service_object = ServiceObject {
            uuid: service.uuid,
            handle: service.handle,
        };
        server.at(path, service_object).await?;
    }
    server.at(APP_PATH, Manager).await?;
    Ok(())
}

pub(crate) async fn register(system: &Connection, adapter: &str) -> zbus::Result<()> {
    let options: HashMap<&str, Value<'_>> = HashMap::new();
    system
        .call_method(
            Some(BLUEZ),
            adapter,
            Some(GATT_MANAGER),
            "RegisterApplication",
            &(object_path(APP_PATH), options),
        )
        .await?;
    Ok(())
}

pub(crate) async fn unregister(system: &Connection, adapter: &str) -> zbus::Result<()> {
    tolerate_repeats(
        system
            .call_method(
                Some(BLUEZ),
                adapter,
                Some(GATT_MANAGER),
                "UnregisterApplication",
                &(object_path(APP_PATH),),
            )
            .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bluez_reads_the_objects_in_handle_order() {
        let handles: Vec<u16> = managed_objects()
            .values()
            .filter_map(|interfaces| {
                let properties = interfaces.values().next()?;
                u16::try_from(properties.get("Handle")?).ok()
            })
            .collect();
        assert_eq!(handles.len(), 12);
        assert!(
            handles.windows(2).all(|pair| pair[0] < pair[1]),
            "{handles:x?}"
        );
    }

    #[test]
    fn the_battery_of_a_wireless_mouse_is_not_the_laptops() {
        let dir = crate::shared::test_folder("battery");
        let supply = |name: &str, attributes: &[(&str, &str)]| {
            let folder = dir.join(name);
            fs::create_dir_all(&folder).expect("a supply");
            for (attribute, value) in attributes {
                fs::write(folder.join(attribute), format!("{value}\n")).expect("an attribute");
            }
        };
        let mouse = [("type", "Battery"), ("scope", "Device"), ("capacity", "15")];
        supply("hidpp_battery_0", &mouse);
        assert_eq!(battery_percent(&dir), FULL_BATTERY_PERCENT);
        supply("BAT0", &[("type", "Battery"), ("capacity", "60")]);
        assert_eq!(battery_percent(&dir), 60);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn both_reports_have_a_path() {
        assert_ne!(
            report_path(ReportKind::Mouse),
            report_path(ReportKind::Keyboard)
        );
    }
}
