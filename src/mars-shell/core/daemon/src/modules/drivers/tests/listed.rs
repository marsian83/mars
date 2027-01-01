use super::*;

const USB_NAMES: &str = "usr/share/hwdata/usb.ids";

impl Machine {
    fn interface(&self, device: &str, number: &str, class: [&str; 3], driver: Option<&str>) {
        self.usb_interface(device, number, driver);
        let folder = format!("sys/bus/usb/devices/{device}/{device}:{number}");
        for (file, value) in [
            "bInterfaceClass",
            "bInterfaceSubClass",
            "bInterfaceProtocol",
        ]
        .into_iter()
        .zip(class)
        {
            self.file(&format!("{folder}/{file}"), &format!("{value}\n"));
        }
    }
}

#[test]
fn bluetooth_and_cameras_are_listed_with_their_names_and_drivers() {
    let machine = Machine::new("listed");
    machine.file(USB_NAMES, "8087  Intel Corp.\n\t0032  AX210 Bluetooth\n");
    machine.usb("3-1", "8087", "0032");
    machine.interface("3-1", "1.0", ["e0", "01", "01"], Some("btusb"));
    machine.interface("3-1", "1.1", ["e0", "01", "01"], Some("btusb"));
    machine.usb("3-2", "04f2", "b7b6");
    machine.file("sys/bus/usb/devices/3-2/product", "USB2.0 HD webcam\n");
    machine.interface("3-2", "1.0", ["0e", "01", "00"], Some("uvcvideo"));
    machine.usb("3-3", "046d", "c52b");
    machine.interface("3-3", "1.0", ["03", "01", "01"], Some("usbhid"));
    let page = machine.page();
    assert_eq!(kinds(&page), ["bluetooth", "camera", "processor"]);
    let bluetooth = device(&page, "usb:8087:0032");
    assert_eq!(bluetooth["name"], json!("Intel AX210 Bluetooth"));
    assert_eq!(bluetooth["module"], json!("btusb"));
    assert_eq!(bluetooth["card"], Value::Null);
    let camera = device(&page, "usb:04f2:b7b6");
    assert_eq!(camera["name"], json!("USB2.0 HD webcam"));
    assert_eq!(camera["about"], json!("Camera"));
}

#[test]
fn a_camera_the_catalog_has_a_driver_for_is_listed_once_with_its_card() {
    let machine = camera_machine("listed-catalog");
    machine.usb("1-4", "04f2", "b7b6");
    machine.interface("1-4", "1.0", ["0e", "01", "00"], None);
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[camera_entry("cam", "usb = [\"04f2:b7b6\"]", "uvcvideo")],
    );
    let page = machine.page();
    assert_eq!(ids_of(&page, "usb:04f2:b7b6"), 1);
    assert_ne!(device(&page, "usb:04f2:b7b6")["card"], Value::Null);
}

#[test]
fn a_part_that_misses_its_firmware_says_so() {
    let machine = Machine::new("listed-firmware");
    machine.pci("0000:00:14.3", WIRELESS, ("8086", "a840"), Some("iwlwifi"));
    let facts = Facts::read(
        &Places::under(machine.root.clone()),
        true,
        HashSet::from(["0000:00:14.3".to_string()]),
        Kept::default(),
    );
    assert_eq!(
        device(&page::page(&facts), "pci:0000:00:14.3")["about"],
        json!("Wi-Fi, firmware missing")
    );
}

#[test]
fn a_wireless_card_that_runs_after_a_failed_firmware_load_misses_nothing() {
    let machine = Machine::new("listed-firmware-older");
    let card = "0000:00:14.3";
    machine.pci(card, WIRELESS, ("8086", "a840"), Some("iwlwifi"));
    machine.file(
        &format!("sys/bus/pci/devices/{card}/ieee80211/phy0/name"),
        "phy0\n",
    );
    let facts = Facts::read(
        &Places::under(machine.root.clone()),
        true,
        HashSet::from([card.to_string()]),
        Kept::default(),
    );
    assert_eq!(
        device(&page::page(&facts), "pci:0000:00:14.3")["about"],
        json!("Wi-Fi")
    );
}

#[test]
fn a_part_the_hardware_list_does_not_know_is_named_by_its_maker_and_kind() {
    let machine = Machine::new("listed-unnamed");
    machine.pci("0000:01:00.1", AUDIO, ("10de", "10fa"), None);
    machine.pci("0000:02:00.0", WIRELESS, ("1d6b", "0001"), None);
    let page = machine.page();
    let name = |id: &str| device(&page, id)["name"].clone();
    assert_eq!(name("pci:0000:01:00.1"), json!("NVIDIA sound device"));
    assert_eq!(name("pci:0000:02:00.0"), json!("Unknown network device"));
}
