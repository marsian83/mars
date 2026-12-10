use std::collections::HashMap;
use std::fmt::Write;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use tokio::time;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;
use zbus::zvariant::Value;

use crate::steps::StepError;

const IWD: &str = "net.connman.iwd";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
const STATION: &str = "net.connman.iwd.Station";
const NETWORK: &str = "net.connman.iwd.Network";
const CONNECTED: &str = "connected";
const SERVICE_UNKNOWN: &str = "org.freedesktop.DBus.Error.ServiceUnknown";
const IWD_STATE: &str = "/var/lib/iwd";
const PROFILE_KINDS: [&str; 2] = ["psk", "open"];
const IWD_TIMEOUT: Duration = Duration::from_secs(10);

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

pub(super) async fn connected_profile(effect: &DiskEffect) -> Result<Option<PathBuf>, StepError> {
    let objects = match time::timeout(IWD_TIMEOUT, managed_objects()).await {
        Ok(Ok(objects)) => objects,
        Ok(Err(zbus::Error::MethodError(name, _, _))) if name.as_str() == SERVICE_UNKNOWN => {
            return Ok(None);
        }
        Ok(Err(error)) => return Err(iwd_failed(&error.to_string(), effect)),
        Err(_) => return Err(iwd_failed("iwd did not answer", effect)),
    };
    let Some((name, kind)) = connected_network(&objects) else {
        return Ok(None);
    };
    let Some(file_name) = profile_file_name(&name, &kind) else {
        return Ok(None);
    };
    let path = PathBuf::from(IWD_STATE).join(file_name);
    match tokio::fs::try_exists(&path).await {
        Ok(true) => Ok(Some(path)),
        Ok(false) => Ok(None),
        Err(error) => Err(iwd_failed(
            &format!("reading {}: {error}", path.display()),
            effect,
        )),
    }
}

async fn managed_objects() -> zbus::Result<Objects> {
    let connection = Connection::system().await?;
    let reply = connection
        .call_method(
            Some(IWD),
            "/",
            Some(OBJECT_MANAGER),
            "GetManagedObjects",
            &(),
        )
        .await?;
    reply.body().deserialize()
}

fn connected_network(objects: &Objects) -> Option<(String, String)> {
    let network = objects.values().find_map(|interfaces| {
        let station = interfaces.get(STATION)?;
        if text(station.get("State")?)? != CONNECTED {
            return None;
        }
        text(station.get("ConnectedNetwork")?)
    })?;
    let properties = objects
        .iter()
        .find(|(path, _)| path.as_str() == network)
        .and_then(|(_, interfaces)| interfaces.get(NETWORK))?;
    Some((
        text(properties.get("Name")?)?,
        text(properties.get("Type")?)?,
    ))
}

fn text(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Str(text) => Some(text.as_str().to_owned()),
        Value::ObjectPath(path) => Some(path.as_str().to_owned()),
        _ => None,
    }
}

fn profile_file_name(ssid: &str, kind: &str) -> Option<String> {
    if ssid.is_empty() || !PROFILE_KINDS.contains(&kind) {
        return None;
    }
    let plain = ssid
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || " _-".contains(character));
    if plain {
        return Some(format!("{ssid}.{kind}"));
    }
    let mut name = String::from("=");
    for byte in ssid.bytes() {
        write!(name, "{byte:02x}").expect("writing to a String never fails");
    }
    Some(format!("{name}.{kind}"))
}

fn iwd_failed(why: &str, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::ToolFailed, effect.clone())
        .because(FailureReason::WifiProfileNotFound)
        .with_line(why)
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::ObjectPath;

    use super::*;

    #[test]
    fn profiles_are_named_as_iwd_names_them() {
        assert_eq!(
            profile_file_name("Home Wifi", "psk").as_deref(),
            Some("Home Wifi.psk")
        );
        assert_eq!(
            profile_file_name("Café", "psk").as_deref(),
            Some("=436166c3a9.psk")
        );
        assert_eq!(
            profile_file_name("a.b", "open").as_deref(),
            Some("=612e62.open")
        );
        assert_eq!(profile_file_name("Office", "8021x"), None);
        assert_eq!(profile_file_name("", "psk"), None);
    }

    fn owned(value: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(value).unwrap()
    }

    #[test]
    fn the_connected_station_names_its_network() {
        let network = "/net/connman/iwd/0/3/486f6d65_psk";
        let mut objects = Objects::new();
        let station = HashMap::from([
            ("State".to_owned(), owned(Value::from(CONNECTED))),
            (
                "ConnectedNetwork".to_owned(),
                owned(Value::from(ObjectPath::try_from(network).unwrap())),
            ),
        ]);
        objects.insert(
            OwnedObjectPath::try_from("/net/connman/iwd/0/3").unwrap(),
            HashMap::from([(STATION.to_owned(), station)]),
        );
        let properties = HashMap::from([
            ("Name".to_owned(), owned(Value::from("Home"))),
            ("Type".to_owned(), owned(Value::from("psk"))),
        ]);
        objects.insert(
            OwnedObjectPath::try_from(network).unwrap(),
            HashMap::from([(NETWORK.to_owned(), properties)]),
        );
        assert_eq!(
            connected_network(&objects),
            Some(("Home".to_owned(), "psk".to_owned()))
        );
    }
}
