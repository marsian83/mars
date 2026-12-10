#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use mars_efi::BootNumber;
use mars_efi::Change;
use mars_efi::DevicePathFault;
use mars_efi::Difference;
use mars_efi::DirStore;
use mars_efi::FirmwareSnapshot;
use mars_efi::Guid;
use mars_efi::LoadOption;
use mars_efi::LoadOptionFault;
use mars_efi::OurEntry;
use mars_efi::Restore;
use mars_efi::Variable;
use mars_efi::VariableName;
use mars_efi::VariableStore;
use mars_efi::differences;
use mars_efi::encode_boot_numbers;
use tempfile::TempDir;

const SYSTEMD_BOOT_ENTRY: &str = "
    0100000074004c0069006e0075007800200042006f006f00740020004d006100
    6e006100670065007200000004012a0001000000000800000000000000001000
    000000006e5f9a0b2d1c3f4e8a9b0c1d2e3f4a5b0202040446005c0045004600
    49005c00730079007300740065006d0064005c00730079007300740065006d00
    64002d0062006f006f0074007800360034002e0065006600690000007fff0400";

const WINDOWS_BOOT_MANAGER: &str = "
    010000007400570069006e0064006f0077007300200042006f006f0074002000
    4d0061006e006100670065007200000004012a00010000000008000000000000
    0020030000000000218f3e5ba077554c9e1b2a6f0d9c3e440202040446005c00
    4500460049005c004d006900630072006f0073006f00660074005c0042006f00
    6f0074005c0062006f006f0074006d006700660077002e006500660069000000
    7fff040057494e444f5753000100000088000000780000004200430044004f00
    42004a004500430054003d007b00390064006500610038003600320063002d00
    35006300640064002d0034006500370030002d0061006300630031002d006600
    330032006200330034003400640034003700390035007d000000000000000000
    000000000000000000000000";

const FIRMWARE_DISK_ENTRY: &str = "
    01000000200055004500460049002000510045004d0055002000510045004d00
    5500200048004100520044004400490053004b002000000002010c00d041030a
    0000000001010600021f03120a000000ffff00007fff04004eac0881119f594d
    850ee21a522c59b2";

const OUR_ESP: &str = "0b9a5f6e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
const SYSTEMD_BOOT: &str = r"\EFI\systemd\systemd-bootx64.efi";

fn bytes(hex: &str) -> Vec<u8> {
    let digits: Vec<u8> = hex.bytes().filter(u8::is_ascii_hexdigit).collect();
    digits
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn ours(label: &str) -> OurEntry {
    OurEntry {
        esp_partuuid: OUR_ESP.parse().unwrap(),
        loader_path: SYSTEMD_BOOT.to_owned(),
        label: label.to_owned(),
    }
}

#[test]
fn a_systemd_boot_entry_names_its_partition_and_loader_and_writes_back_the_same_bytes() {
    let raw = bytes(SYSTEMD_BOOT_ENTRY);
    let option = LoadOption::parse(&raw).unwrap();
    assert_eq!(option.description(), "Linux Boot Manager");
    assert!(option.is_active());
    assert!(option.optional_data.is_empty());
    let loader = option.device_path.loader().unwrap();
    assert_eq!(loader.partition.partition_number, 1);
    assert_eq!(loader.partition.start_lba, 0x800);
    assert_eq!(loader.partition.size_lba, 0x10_0000);
    assert_eq!(
        loader.partition.partition_guid.unwrap().to_string(),
        OUR_ESP
    );
    assert_eq!(loader.path, SYSTEMD_BOOT);
    assert_eq!(option.to_bytes(), raw);
}

#[test]
fn windows_boot_manager_keeps_its_optional_data_through_a_round_trip() {
    let raw = bytes(WINDOWS_BOOT_MANAGER);
    let option = LoadOption::parse(&raw).unwrap();
    assert_eq!(option.description(), "Windows Boot Manager");
    assert_eq!(option.optional_data.len(), 136);
    assert!(option.optional_data.starts_with(b"WINDOWS\0"));
    let loader = option.device_path.loader().unwrap();
    assert_eq!(
        loader.partition.partition_guid.unwrap().to_string(),
        "5b3e8f21-77a0-4c55-9e1b-2a6f0d9c3e44"
    );
    assert_eq!(loader.path, r"\EFI\Microsoft\Boot\bootmgfw.efi");
    assert_eq!(option.to_bytes(), raw);
}

#[test]
fn a_firmware_disk_entry_has_no_loader_and_still_round_trips() {
    let raw = bytes(FIRMWARE_DISK_ENTRY);
    let option = LoadOption::parse(&raw).unwrap();
    assert_eq!(option.description(), "UEFI QEMU QEMU HARDDISK ");
    assert_eq!(option.device_path.nodes().len(), 4);
    assert_eq!(option.device_path.loader(), None);
    assert_eq!(option.to_bytes(), raw);
}

#[test]
fn damaged_options_are_refused_not_guessed() {
    let raw = bytes(SYSTEMD_BOOT_ENTRY);
    let mut too_long_path = raw.clone();
    too_long_path[4] = 0xff;
    assert_eq!(
        LoadOption::parse(&too_long_path),
        Err(LoadOptionFault::PathPastEnd)
    );
    let mut short_node = raw.clone();
    let hard_drive_at = 6 + 38;
    short_node[hard_drive_at + 2] = 2;
    assert_eq!(
        LoadOption::parse(&short_node),
        Err(LoadOptionFault::DevicePath(DevicePathFault::NodeTooShort))
    );
    let mut no_end = raw.clone();
    let end_at = raw.len() - 4;
    no_end[end_at] = 0x04;
    no_end[end_at + 1] = 0x04;
    assert!(LoadOption::parse(&no_end).is_err());
    let mut wrong_hard_drive = raw.clone();
    wrong_hard_drive[hard_drive_at + 2] = 41;
    assert!(LoadOption::parse(&wrong_hard_drive).is_err());
    assert_eq!(
        LoadOption::parse(&raw[..20]),
        Err(LoadOptionFault::Description)
    );
    assert_eq!(LoadOption::parse(&raw[..5]), Err(LoadOptionFault::TooShort));
}

#[test]
fn guids_read_and_print_in_the_firmware_byte_order() {
    let guid: Guid = "8be4df61-93ca-11d2-aa0d-00e098032b8c".parse().unwrap();
    assert_eq!(guid, Guid::EFI_GLOBAL);
    assert_eq!(guid.as_bytes()[..4], [0x61, 0xdf, 0xe4, 0x8b]);
    assert_eq!(guid.to_string(), "8be4df61-93ca-11d2-aa0d-00e098032b8c");
    assert!(
        "+be4df61-93ca-11d2-aa0d-00e098032b8c"
            .parse::<Guid>()
            .is_err()
    );
    assert!(
        "8be4df61-93ca-11d2-aa0d-00e098032b8"
            .parse::<Guid>()
            .is_err()
    );
}

#[test]
fn only_upper_case_boot_numbers_of_the_global_vendor_are_boot_options() {
    let name: VariableName = "Boot000A-8be4df61-93ca-11d2-aa0d-00e098032b8c"
        .parse()
        .unwrap();
    assert_eq!(BootNumber::of_variable(&name), Some(BootNumber(10)));
    let lower: VariableName = "Boot000a-8be4df61-93ca-11d2-aa0d-00e098032b8c"
        .parse()
        .unwrap();
    assert_eq!(BootNumber::of_variable(&lower), None);
    assert_eq!(
        BootNumber::of_variable(&VariableName::global("BootNext")),
        None
    );
    assert_eq!(
        BootNumber::of_variable(&VariableName::mars("Boot0001")),
        None
    );
}

#[test]
fn an_entry_is_ours_only_with_our_label_partition_and_loader() {
    let option = LoadOption::parse(&bytes(SYSTEMD_BOOT_ENTRY)).unwrap();
    assert!(ours("Linux Boot Manager").is_ours(&option));
    assert!(ours("Linux Boot Manager").starts_our_loader(&option));
    assert!(!ours("Mars").is_ours(&option));
    let elsewhere = OurEntry {
        esp_partuuid: "5b3e8f21-77a0-4c55-9e1b-2a6f0d9c3e44".parse().unwrap(),
        ..ours("Linux Boot Manager")
    };
    assert!(!elsewhere.starts_our_loader(&option));
}

struct Firmware {
    _dir: TempDir,
    store: DirStore,
}

impl Firmware {
    fn with_windows() -> Self {
        let dir = TempDir::new().unwrap();
        let store = DirStore::new(dir.path().to_owned());
        let firmware = Self { _dir: dir, store };
        firmware.put_entry(0, WINDOWS_BOOT_MANAGER);
        firmware.put_entry(1, FIRMWARE_DISK_ENTRY);
        firmware.put_global(
            "BootOrder",
            encode_boot_numbers(&[BootNumber(0), BootNumber(1)]),
        );
        firmware.put_global("Timeout", vec![3, 0]);
        firmware
    }

    fn put_entry(&self, number: u16, hex: &str) {
        self.store
            .put(
                &BootNumber(number).variable_name(),
                &Variable::stored(bytes(hex)),
            )
            .unwrap();
    }

    fn put_global(&self, name: &str, data: Vec<u8>) {
        self.store
            .put(&VariableName::global(name), &Variable::stored(data))
            .unwrap();
    }

    fn snapshot(&self) -> FirmwareSnapshot {
        FirmwareSnapshot::take(&self.store).unwrap()
    }
}

#[test]
fn a_snapshot_keeps_every_boot_variable_and_survives_the_journal() {
    let firmware = Firmware::with_windows();
    firmware
        .store
        .write(
            &VariableName::mars("MarsInstall"),
            &Variable::stored(b"x".to_vec()),
        )
        .unwrap();
    let snapshot = firmware.snapshot();
    assert_eq!(
        snapshot.entries.keys().copied().collect::<Vec<_>>(),
        [BootNumber(0), BootNumber(1)]
    );
    assert_eq!(snapshot.order().unwrap(), [BootNumber(0), BootNumber(1)]);
    assert_eq!(snapshot.next().unwrap(), None);
    assert_eq!(snapshot.timeout_seconds().unwrap(), Some(3));
    let json = serde_json::to_string(&snapshot).unwrap();
    let back: FirmwareSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(back, snapshot);
}

#[test]
fn a_boot_order_of_odd_length_makes_the_snapshot_fail() {
    let firmware = Firmware::with_windows();
    firmware.put_global("BootOrder", vec![0, 0, 1]);
    assert!(FirmwareSnapshot::take(&firmware.store).is_err());
}

#[test]
fn restore_deletes_only_the_entry_we_made_and_puts_order_and_next_back() {
    let firmware = Firmware::with_windows();
    let before = firmware.snapshot();
    let our_entry = SYSTEMD_BOOT_ENTRY;
    firmware.put_entry(2, our_entry);
    firmware.put_global(
        "BootOrder",
        encode_boot_numbers(&[BootNumber(2), BootNumber(0), BootNumber(1)]),
    );
    firmware.put_global("BootNext", encode_boot_numbers(&[BootNumber(2)]));
    let now = firmware.snapshot();
    let steps = Restore::toward(
        &before,
        &now,
        Some(BootNumber(2)),
        &ours("Linux Boot Manager"),
    )
    .unwrap();
    assert_eq!(steps.boot_next, Change::Delete);
    assert_eq!(steps.delete_entry, Some(BootNumber(2)));
    assert_eq!(
        steps.boot_order,
        Change::Set(vec![BootNumber(0), BootNumber(1)])
    );
    assert_eq!(steps.timeout, Change::Keep);
    assert_eq!(steps.left_alone, None);
    assert_eq!(
        differences(&before, &now, Some(BootNumber(2))).unwrap(),
        [
            Difference::CreatedStillThere(BootNumber(2)),
            Difference::OrderDiffers,
            Difference::NextDiffers
        ]
    );
}

#[test]
fn a_snapshot_without_our_entry_is_the_firmware_as_it_was_before_it() {
    let firmware = Firmware::with_windows();
    let before = firmware.snapshot();
    firmware.put_entry(2, SYSTEMD_BOOT_ENTRY);
    firmware.put_global(
        "BootOrder",
        encode_boot_numbers(&[BootNumber(2), BootNumber(0), BootNumber(1)]),
    );
    firmware.put_global("BootNext", encode_boot_numbers(&[BootNumber(2)]));
    let without = firmware.snapshot().without_entry(BootNumber(2)).unwrap();
    assert_eq!(without, before);
}

#[test]
fn an_entry_under_our_number_that_is_not_ours_is_left_alone() {
    let firmware = Firmware::with_windows();
    let before = firmware.snapshot();
    firmware.put_entry(2, FIRMWARE_DISK_ENTRY);
    let now = firmware.snapshot();
    let steps = Restore::toward(
        &before,
        &now,
        Some(BootNumber(2)),
        &ours("Linux Boot Manager"),
    )
    .unwrap();
    assert_eq!(steps.delete_entry, None);
    assert_eq!(steps.left_alone, Some(BootNumber(2)));
}

#[test]
fn a_changed_windows_entry_is_a_difference() {
    let firmware = Firmware::with_windows();
    let before = firmware.snapshot();
    firmware.put_entry(0, SYSTEMD_BOOT_ENTRY);
    let after = firmware.snapshot();
    assert_eq!(
        differences(&before, &after, None).unwrap(),
        [Difference::EntryChanged(BootNumber(0))]
    );
}

#[test]
fn the_store_writes_only_our_own_variables() {
    let firmware = Firmware::with_windows();
    let refused = firmware.store.write(
        &VariableName::global("BootNext"),
        &Variable::stored(vec![0, 0]),
    );
    assert_eq!(
        refused.unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert!(
        firmware
            .store
            .delete(&BootNumber(0).variable_name())
            .is_err()
    );
    assert!(
        firmware
            .store
            .read(&BootNumber(0).variable_name())
            .unwrap()
            .is_some()
    );
}

#[test]
fn our_variable_is_written_again_although_the_kernel_made_it_immutable() {
    let dir = TempDir::new().unwrap();
    let store = DirStore::new(dir.path().to_owned());
    let name = VariableName::mars("MarsInstall");
    store.write(&name, &Variable::stored(vec![1])).unwrap();
    assert!(store.is_immutable(&name));
    store.write(&name, &Variable::stored(vec![2])).unwrap();
    assert_eq!(store.read(&name).unwrap().unwrap().data, [2]);
}

#[test]
fn a_variable_left_by_an_earlier_boot_is_replaced_and_deleted() {
    let dir = TempDir::new().unwrap();
    let store = DirStore::new(dir.path().to_owned());
    let name = VariableName::mars("MarsInstall");
    store.put(&name, &Variable::stored(vec![1])).unwrap();
    store.write(&name, &Variable::stored(vec![2])).unwrap();
    store.put(&name, &Variable::stored(vec![3])).unwrap();
    store.delete(&name).unwrap();
    assert!(store.read(&name).unwrap().is_none());
}
