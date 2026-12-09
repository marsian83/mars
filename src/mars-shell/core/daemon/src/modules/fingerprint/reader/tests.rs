use std::env;
use std::process;

use super::*;

const HWDB: &str = "# This file is part of systemd.\n\
        usb:v9999p9999*\n\
        \n\
        # Supported by libfprint driver egismoc\n\
        usb:v1C7Ap0582*\n\
        usb:v1c7ap05a1*\n\
         ID_AUTOSUSPEND=1\n\
        \n\
        # Known unsupported devices\n\
        usb:v1C7Ap05A5*\n\
         ID_AUTOSUSPEND=1\n";

fn id(vendor: u16, product: u16) -> UsbId {
    UsbId { vendor, product }
}

fn sysroot(case: &str, devices: &[(&str, &str, &str)]) -> PathBuf {
    let root = env::temp_dir().join(format!("mars-fingerprint-{case}-{}", process::id()));
    fs::remove_dir_all(&root).ok();
    let hwdb = root.join(KNOWN_READERS);
    fs::create_dir_all(hwdb.parent().unwrap()).unwrap();
    fs::write(&hwdb, HWDB).unwrap();
    for (name, vendor, product) in devices {
        let device = root.join(USB_DEVICES).join(name);
        fs::create_dir_all(&device).unwrap();
        fs::write(device.join(VENDOR_FILE), format!("{vendor}\n")).unwrap();
        fs::write(device.join(PRODUCT_FILE), format!("{product}\n")).unwrap();
    }
    root
}

#[test]
fn both_sections_are_read_in_either_hex_case_and_lines_before_them_are_neither() {
    let known = KnownReaders::parse(HWDB);
    assert_eq!(known.kind_of(id(0x1c7a, 0x0582)), ReaderKind::Supported);
    assert_eq!(known.kind_of(id(0x1c7a, 0x05a1)), ReaderKind::Supported);
    assert_eq!(known.kind_of(id(0x1c7a, 0x05a5)), ReaderKind::Unsupported);
    assert_eq!(known.kind_of(id(0x9999, 0x9999)), ReaderKind::None);
}

#[test]
fn a_supported_reader_is_listed_before_an_unsupported_one() {
    let root = sysroot(
        "both",
        &[
            ("1-1", "1c7a", "05a5"),
            ("3-6", "1c7a", "0582"),
            ("2-1", "046d", "c52b"),
        ],
    );
    let listing = scan(&root, None).listing;
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(listing.kind, ReaderKind::Supported);
    assert_eq!(
        listing.to_json(),
        json!({"reader": "supported", "usb": "1c7a:0582", "listed": true})
    );
}

#[test]
fn an_unsupported_reader_is_listed_with_its_usb_id() {
    let root = sysroot("unsupported", &[("3-6", "1c7a", "05a5")]);
    let listing = scan(&root, None).listing;
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        listing.to_json(),
        json!({"reader": "unsupported", "usb": "1c7a:05a5", "listed": true})
    );
}

#[test]
fn no_reader_plugged_in_lists_none() {
    let root = sysroot("none", &[("2-1", "046d", "c52b")]);
    let listing = scan(&root, None).listing;
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        listing.to_json(),
        json!({"reader": "none", "usb": null, "listed": false})
    );
}

#[test]
fn the_maker_is_the_devices_own_word_else_none() {
    let root = sysroot("maker", &[("3-6", "1c7a", "05a5"), ("2-1", "046d", "c52b")]);
    fs::write(
        root.join(USB_DEVICES).join("3-6").join(MAKER_FILE),
        "LighTuning Technology Inc.\n",
    )
    .unwrap();
    let named = maker(&root, id(0x1c7a, 0x05a5));
    let unnamed = maker(&root, id(0x046d, 0xc52b));
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(named.as_deref(), Some("LighTuning Technology Inc."));
    assert_eq!(unnamed, None);
}

#[test]
fn the_known_readers_are_parsed_again_only_when_the_file_changes() {
    let root = sysroot("kept", &[]);
    let first = scan(&root, None).known;
    let again = scan(&root, Some(Arc::clone(&first))).known;
    let stale = Arc::new(KnownReaders::default());
    let reread = scan(&root, Some(stale)).known;
    fs::remove_dir_all(&root).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(reread.kind_of(id(0x1c7a, 0x0582)), ReaderKind::Supported);
}

#[test]
fn only_a_reader_the_list_doesnt_call_supported_waits_for_fprintds_word() {
    let root = sysroot("unsupported-asks", &[("3-6", "1c7a", "05a5")]);
    let unsupported = scan(&root, None);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(unsupported.unconfirmed, Some(id(0x1c7a, 0x05a5)));

    let root = sysroot("supported-asks", &[("3-6", "1c7a", "0582")]);
    let supported = scan(&root, None);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(supported.unconfirmed, None);
}

#[test]
fn an_unlisted_device_asks_nobody_even_from_a_reader_maker() {
    let root = sysroot(
        "unlisted",
        &[("1-1", "046d", "c52b"), ("1-2", "1c7a", "0601")],
    );
    let found = scan(&root, None);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(found.listing, Listing::default());
    assert_eq!(found.unconfirmed, None);
}

#[test]
fn an_unsupported_reader_fprintd_serves_is_listed_supported() {
    let root = sysroot("served", &[("3-6", "1c7a", "05a5")]);
    let found = scan(&root, None);
    fs::remove_dir_all(&root).unwrap();
    let served = found.listing.confirmed(
        found
            .unconfirmed
            .map(|usb| Confirming { usb, serves: true }),
    );
    assert_eq!(
        served.to_json(),
        json!({"reader": "supported", "usb": "1c7a:05a5", "listed": true})
    );
    let not_served = found
        .listing
        .confirmed(found.unconfirmed.map(Confirming::asked));
    assert_eq!(not_served.kind, ReaderKind::Unsupported);
}

#[test]
fn only_a_usb_device_coming_or_going_is_a_change() {
    let plugged = Uevent::parse(b"add@/x\0ACTION=add\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0");
    let interface = Uevent::parse(b"add@/x\0ACTION=add\0SUBSYSTEM=usb\0DEVTYPE=usb_interface\0");
    let bound = Uevent::parse(b"bind@/x\0ACTION=bind\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0");
    let unplugged = Uevent::parse(b"remove@/x\0ACTION=remove\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0");
    assert!(is_usb_device_change(&plugged));
    assert!(is_usb_device_change(&unplugged));
    assert!(!is_usb_device_change(&interface));
    assert!(!is_usb_device_change(&bound));
}
