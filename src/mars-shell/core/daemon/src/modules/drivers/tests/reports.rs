use mars_redaction::{PrivateWords, Redaction};

use super::super::kernel_lines::about_modules;
use super::super::report::{self, Header, KernelLog};
use super::*;
use crate::modules::about::report::KEPT_WORDS;

const KERNEL_LINES: &str = "nvidia: module verification failed: signature and/or required key missing\n\
    NVRM: GPU 0000:01:00.0: RmInitAdapter failed!\n\
    [drm:nv_drm_load [nvidia_drm]] *ERROR* [nvidia-drm] [GPU ID 0x00000100] Failed to allocate\n\
    nouveau 0000:01:00.0: gsp: init failed\n\
    nouveau 0000:01:00.0: gsp: init failed\n\
    Bluetooth: hci0: connection from 11:22:33:AA:BB:CC refused\n\
    usb 3-6: SerialNumber: 123456\n\
    input: Alice's Earbuds as /devices/pci0000:00/0000:01:00.0/input/input5\n\
    wlan0: associated with aa:bb:cc:dd:ee:ff\n";

fn modules(names: &[&str]) -> HashSet<String> {
    names.iter().map(ToString::to_string).collect()
}

fn hiding(users: &[&str], hosts: &[&str]) -> Redaction {
    let set = |names: &[&str]| names.iter().map(ToString::to_string).collect();
    let private = PrivateWords {
        users: set(users),
        hosts: set(hosts),
        ..PrivateWords::default()
    };
    Redaction::new(&private, KEPT_WORDS)
}

#[test]
fn only_lines_the_listed_drivers_wrote_are_kept_once_each() {
    let lines = about_modules(
        KERNEL_LINES,
        &modules(&["nvidia", "nouveau"]),
        &hiding(&[], &[]),
    );
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines[2].contains("[nvidia_drm]"));
    assert!(lines[3].starts_with("nouveau"));
}

#[test]
fn addresses_names_serials_and_uuids_are_left_out() {
    let lines = "btusb 3-6: 11:22:33:AA:BB:CC on alice-laptop for Alice\n\
                 btusb 3-6: serial 99\n\
                 btusb 3-6: GPU-01234567-89ab-cdef-0123-456789abcdef is malice\n\
                 Bluetooth: hci0: from 11:22:33:AA:BB:CC\n";
    let names = hiding(&["alice"], &["alice-laptop"]);
    let kept = about_modules(lines, &modules(&["btusb"]), &names).join("\n");
    for private in [
        "11:22:33",
        " alice",
        "laptop",
        "for Alice",
        "serial",
        "456789abcdef",
    ] {
        assert!(!kept.contains(private), "{private} in {kept}");
    }
    assert!(kept.contains("malice"));
    assert_eq!(kept.lines().count(), 3);
}

#[test]
fn a_long_log_keeps_its_last_lines() {
    let lines: Vec<String> = (0..100).map(|n| format!("xe 0000:00:02.0: {n}")).collect();
    let kept = about_modules(&lines.join("\n"), &modules(&["xe"]), &hiding(&[], &[]));
    assert_eq!(kept.len(), 40);
    assert!(kept[39].ends_with(": 99"));
}

#[test]
fn a_report_names_the_computer_its_parts_the_trial_and_both_starts() {
    let machine = hybrid_laptop("report", &[("7.3.6-arch1-1", "linux")]);
    machine.package("nvidia-open", BOOTED_AT - 60);
    machine.file(
        "var/lib/mars-drivers/off",
        "why=session_failed\nkernel=\nat=1\n",
    );
    let header = Header {
        computer: Some("Aurora Book 14".into()),
        mars: Some("2026.12.22".into()),
        linux: None,
    };
    let log = KernelLog {
        this_start: Some(String::new()),
        previous_start: Some(KERNEL_LINES.to_string()),
    };
    let text = report::text(&machine.facts(), &header, &log, &hiding(&[], &[]));
    for expected in [
        "Computer: Aurora Book 14\nMars: 2026.12.22\nLinux: unknown\n",
        ": nouveau\n",
        "NVIDIA's driver: turned off: the desktop couldn't start",
        "Packages: intel-ucode 1.0-1, nvidia-open 1.0-1",
        "From the system log:\nNo warnings about these parts.",
        "the start before:\nnvidia: module verification failed",
    ] {
        assert!(text.contains(expected), "{expected} not in {text}");
    }
    let unread = report::text(
        &machine.facts(),
        &header,
        &KernelLog::default(),
        &hiding(&[], &[]),
    );
    assert!(unread.contains("may not be allowed to read it"));
    assert!(unread.contains("the start before:\nNothing is kept from it."));
}

#[test]
fn the_nvidia_firmware_every_computer_has_is_not_one_of_the_reports_drivers() {
    let machine = Machine::new("report-firmware");
    machine.package("linux-firmware-nvidia", BOOTED_AT - 60);
    machine.nvidia_580_from_the_aur();
    let text = report::text(
        &machine.facts(),
        &Header::default(),
        &KernelLog::default(),
        &hiding(&[], &[]),
    );
    assert!(
        text.contains("Packages: nvidia-580xx-dkms 580.1-1\n"),
        "{text}"
    );
}

#[test]
fn a_part_named_after_its_owner_is_not_in_the_report() {
    let machine = Machine::new("report-owner");
    machine.pci(LAPTOP_INTEL, DISPLAY, ("8086", "64a0"), Some("xe"));
    machine.usb("3-2", "04f2", "b7b6");
    machine.file("sys/bus/usb/devices/3-2/product", "Al camera\n");
    let camera = "sys/bus/usb/devices/3-2/3-2:1.0";
    machine.file(&format!("{camera}/bInterfaceClass"), "0e\n");
    machine.file(&format!("{camera}/bInterfaceSubClass"), "01\n");
    let text = report::text(
        &machine.facts(),
        &Header::default(),
        &KernelLog::default(),
        &hiding(&["al"], &[]),
    );
    assert!(text.contains("<user> camera"), "{text}");
    assert!(!text.contains("Al camera"));
}
