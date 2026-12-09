use std::env;
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::thread;

use super::firmware::{self, Firmware};
use super::root_half::RootHalf;
use super::state::{self, Enrolled, Installed, Machine, State};

const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";

fn firmware(secure_boot: Option<bool>, setup_mode: bool) -> Firmware {
    Firmware {
        secure_boot,
        setup_mode,
        opens_setup: false,
    }
}

fn ready(enrolled: Enrolled) -> Machine {
    Machine {
        installed: Installed {
            image: true,
            sbctl: true,
        },
        enrolled,
        other_os: false,
        finished: true,
    }
}

fn scratch_root(case: &str) -> PathBuf {
    let root = env::temp_dir().join(format!("mars-secureboot-{}-{case}", process::id()));
    fs::remove_dir_all(&root).ok();
    fs::create_dir_all(&root).unwrap();
    root
}

fn variable(root: &Path, name: &str, bytes: &[u8]) {
    let efivars = root.join("sys/firmware/efi/efivars");
    fs::create_dir_all(&efivars).unwrap();
    fs::write(efivars.join(format!("{name}-{GLOBAL}")), bytes).unwrap();
}

fn helper_answering(case: &str, answer: &'static str) -> (PathBuf, thread::JoinHandle<String>) {
    let root = scratch_root(case);
    let folder = root.join("run/mars");
    fs::create_dir_all(&folder).unwrap();
    let listener = UnixListener::bind(folder.join("secureboot.sock")).unwrap();
    let heard = thread::spawn(move || {
        let (mut caller, _) = listener.accept().unwrap();
        let mut request = String::new();
        BufReader::new(&caller).read_line(&mut request).unwrap();
        caller.write_all(answer.as_bytes()).unwrap();
        request
    });
    (root, heard)
}

#[test]
fn a_variable_is_four_attribute_bytes_then_its_value() {
    assert_eq!(firmware::flag_in(&[6, 0, 0, 0, 1]), Some(true));
    assert_eq!(firmware::flag_in(&[6, 0, 0, 0, 0]), Some(false));
}

#[test]
fn a_variable_of_another_size_or_value_says_nothing() {
    assert_eq!(firmware::flag_in(&[]), None);
    assert_eq!(firmware::flag_in(&[6, 0, 0, 1]), None);
    assert_eq!(firmware::flag_in(&[6, 0, 0, 0, 1, 0]), None);
    assert_eq!(firmware::flag_in(&[6, 0, 0, 0, 2]), None);
}

#[test]
fn the_firmware_is_read_from_its_variables() {
    let root = scratch_root("read");
    variable(&root, "SecureBoot", &[6, 0, 0, 0, 0]);
    variable(&root, "SetupMode", &[6, 0, 0, 0, 1]);
    let read = Firmware::read(&root).unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(read, firmware(Some(false), true));
}

#[test]
fn a_bios_boot_has_no_efi_folder_and_no_variables() {
    let root = scratch_root("bios");
    let read = Firmware::read(&root).unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(read, Firmware::default());
}

#[test]
fn it_applies_wherever_the_image_is_where_mars_puts_it() {
    let off = firmware(Some(false), false);
    assert_eq!(
        state::state_of(off, ready(Enrolled::No)).map(|seen| seen.state),
        Some(State::Off)
    );
    let elsewhere = Machine {
        installed: Installed {
            image: false,
            sbctl: true,
        },
        ..ready(Enrolled::No)
    };
    assert_eq!(state::state_of(off, elsewhere), None);
}

#[test]
fn windows_beside_it_is_carried_whatever_the_state() {
    let on = firmware(Some(true), false);
    let beside_windows = Machine {
        other_os: true,
        ..ready(Enrolled::Earlier)
    };
    assert_eq!(
        state::state_of(on, beside_windows).map(|seen| seen.other_os),
        Some(true)
    );
}

#[test]
fn a_firmware_without_secure_boot_never_applies() {
    let without = firmware(None, true);
    assert!(!without.has_secure_boot());
    assert_eq!(state::state_of(without, ready(Enrolled::No)), None);
}

#[test]
fn setup_mode_waits_for_turning_on() {
    let setup = firmware(Some(false), true);
    assert_eq!(
        state::state_of(setup, ready(Enrolled::No)).map(|seen| seen.state),
        Some(State::SetupMode)
    );
}

#[test]
fn keys_put_in_this_boot_with_secure_boot_still_off_are_pending() {
    let off = firmware(Some(false), false);
    let this_boot = ready(Enrolled::ThisBoot);
    assert_eq!(
        state::state_of(off, this_boot).map(|seen| seen.state),
        Some(State::Pending)
    );
}

#[test]
fn keys_put_in_this_boot_are_pending_though_the_firmware_still_says_setup_mode() {
    let setup = firmware(Some(false), true);
    let this_boot = ready(Enrolled::ThisBoot);
    assert_eq!(
        state::state_of(setup, this_boot).map(|seen| seen.state),
        Some(State::Pending)
    );
}

#[test]
fn keys_put_in_before_this_boot_with_secure_boot_off_wait_for_its_switch() {
    let off = firmware(Some(false), false);
    assert_eq!(
        state::state_of(off, ready(Enrolled::Earlier)).map(|seen| seen.state),
        Some(State::SwitchOff)
    );
}

#[test]
fn secure_boot_on_is_on_whoever_holds_the_keys() {
    let on = firmware(Some(true), false);
    assert_eq!(
        state::state_of(on, ready(Enrolled::Earlier)).map(|seen| seen.state),
        Some(State::On)
    );
    assert_eq!(
        state::state_of(on, ready(Enrolled::No)).map(|seen| seen.state),
        Some(State::On)
    );
}

#[test]
fn states_go_on_the_wire_in_snake_case() {
    let words: Vec<String> = [
        State::Off,
        State::SetupMode,
        State::Pending,
        State::SwitchOff,
        State::On,
    ]
    .iter()
    .map(|state| serde_json::to_value(state).unwrap().to_string())
    .collect();
    assert_eq!(
        words,
        [
            "\"off\"",
            "\"setup_mode\"",
            "\"pending\"",
            "\"switch_off\"",
            "\"on\""
        ]
    );
}

#[test]
fn the_helpers_status_is_the_machine() {
    let (root, heard) = helper_answering(
        "status",
        "ok {\"image\":true,\"enrolled\":\"this_boot\",\"other_os\":true,\"sbctl\":true,\"finished\":false}\n",
    );
    let machine = RootHalf::at(root.clone()).machine().unwrap();
    assert_eq!(heard.join().unwrap(), "status\n");
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        machine,
        Machine {
            installed: Installed {
                image: true,
                sbctl: true,
            },
            enrolled: Enrolled::ThisBoot,
            other_os: true,
            finished: false,
        }
    );
}

#[test]
fn keys_in_with_a_boot_file_left_unsigned_are_unfinished() {
    let off = firmware(Some(false), false);
    let left = |enrolled| Machine {
        finished: false,
        ..ready(enrolled)
    };
    let unfinished = |machine| state::state_of(off, machine).map(|seen| seen.unfinished);
    assert_eq!(unfinished(left(Enrolled::ThisBoot)), Some(true));
    assert_eq!(unfinished(left(Enrolled::Earlier)), Some(true));
    assert_eq!(unfinished(left(Enrolled::No)), Some(false));
    assert_eq!(unfinished(ready(Enrolled::Earlier)), Some(false));
    let on = firmware(Some(true), false);
    assert_eq!(
        state::state_of(on, left(Enrolled::Earlier)).map(|seen| (seen.state, seen.unfinished)),
        Some((State::On, true))
    );
}

#[test]
fn without_sbctl_it_applies_only_once_the_keys_are_in() {
    let off = firmware(Some(false), false);
    let without = |enrolled| Machine {
        installed: Installed {
            image: true,
            sbctl: false,
        },
        ..ready(enrolled)
    };
    assert_eq!(state::state_of(off, without(Enrolled::No)), None);
    assert_eq!(
        state::state_of(firmware(Some(true), false), without(Enrolled::No)),
        None
    );
    assert_eq!(
        state::state_of(off, without(Enrolled::Earlier)).map(|seen| (seen.state, seen.sbctl)),
        Some((State::SwitchOff, false))
    );
}

#[test]
fn a_missing_helper_is_a_failed_read_in_plain_words() {
    let root = scratch_root("no-helper");
    let failure = RootHalf::at(root.clone()).machine().unwrap_err();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(failure.code, "unavailable");
    assert!(!failure.msg.contains("setup.sh"), "{}", failure.msg);
}

#[test]
fn without_a_secure_boot_variable_the_helper_is_never_asked() {
    let root = scratch_root("bios-state");
    let state = RootHalf::at(root.clone()).state();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(state.unwrap().seen, None);
}

#[test]
fn a_helper_failure_reads_as_a_sentence() {
    let (root, heard) = helper_answering("failed", "failed: the firmware refused the keys\n");
    let failure = RootHalf::at(root.clone()).enroll().unwrap_err();
    assert_eq!(heard.join().unwrap(), "enroll\n");
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        (failure.error.code, failure.error.msg.as_str()),
        (
            "failed",
            "Secure Boot wasn't turned on: the firmware refused the keys."
        )
    );
    assert!(!failure.keys_in);
}

#[test]
fn a_failure_after_the_keys_went_in_is_told_apart() {
    let (root, heard) = helper_answering(
        "keys-in",
        "failed: the keys went in, but /efi/EFI/mars/mars.efi isn't signed. Don't restart until it is.\n",
    );
    let failure = RootHalf::at(root.clone()).enroll().unwrap_err();
    heard.join().unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert!(failure.keys_in);
    assert_eq!(
        failure.error.msg,
        "Secure Boot wasn't turned on: the keys went in, but /efi/EFI/mars/mars.efi isn't signed. Don't restart until it is."
    );
}

#[test]
fn a_dismissed_password_is_denied() {
    let (root, heard) = helper_answering("denied", "denied\n");
    let failure = RootHalf::at(root.clone()).enroll().unwrap_err();
    heard.join().unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(failure.error.code, "denied");
    assert!(!failure.keys_in);
}

#[test]
fn an_enrolment_answered_ok_is_done() {
    let (root, heard) = helper_answering("ok", "ok\n");
    let outcome = RootHalf::at(root.clone()).enroll();
    heard.join().unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert!(outcome.is_ok());
}

#[test]
fn os_indications_say_whether_the_firmware_opens_its_settings() {
    let opens = scratch_root("indications-on");
    variable(
        &opens,
        "OsIndicationsSupported",
        &[6, 0, 0, 0, 0x41, 0, 0, 0, 0, 0, 0, 0],
    );
    let opens_read = Firmware::read(&opens).unwrap();
    fs::remove_dir_all(&opens).unwrap();
    assert!(opens_read.opens_setup);
    let closed = scratch_root("indications-off");
    variable(
        &closed,
        "OsIndicationsSupported",
        &[6, 0, 0, 0, 0x40, 0, 0, 0, 0, 0, 0, 0],
    );
    let closed_read = Firmware::read(&closed).unwrap();
    fs::remove_dir_all(&closed).unwrap();
    assert!(!closed_read.opens_setup);
}

#[test]
fn indications_of_another_size_say_nothing() {
    assert_eq!(firmware::indications_in(&[6, 0, 0, 0, 1]), None);
    assert_eq!(
        firmware::indications_in(&[6, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]),
        Some(1)
    );
}

#[test]
fn an_unreadable_secure_boot_variable_is_a_failed_read_not_no_secure_boot() {
    let root = scratch_root("unreadable");
    let efivars = root.join("sys/firmware/efi/efivars");
    fs::create_dir_all(efivars.join(format!("SecureBoot-{GLOBAL}"))).unwrap();
    let state = RootHalf::at(root.clone()).state();
    fs::remove_dir_all(&root).unwrap();
    let failure = state.unwrap_err();
    assert_eq!(failure.code, "failed");
    assert!(failure.msg.contains("SecureBoot"), "{}", failure.msg);
}

#[test]
fn without_sbctl_secure_boot_does_not_apply_though_the_firmware_has_it() {
    let (root, heard) = helper_answering(
        "no-sbctl-state",
        "ok {\"image\":true,\"enrolled\":\"no\",\"other_os\":false,\"sbctl\":false,\"finished\":false}\n",
    );
    variable(&root, "SecureBoot", &[6, 0, 0, 0, 0]);
    let state = RootHalf::at(root.clone()).state();
    assert_eq!(heard.join().unwrap(), "status\n");
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(state.unwrap().seen, None);
}

#[test]
fn without_sbctl_keys_already_in_still_apply_and_say_sbctl_is_missing() {
    let (root, heard) = helper_answering(
        "no-sbctl-enrolled",
        "ok {\"image\":true,\"enrolled\":\"earlier\",\"other_os\":false,\"sbctl\":false,\"finished\":true}\n",
    );
    variable(&root, "SecureBoot", &[6, 0, 0, 0, 1]);
    let state = RootHalf::at(root.clone()).state();
    heard.join().unwrap();
    fs::remove_dir_all(&root).unwrap();
    let seen = state.unwrap().seen.unwrap();
    assert_eq!(
        (seen.state, seen.sbctl, seen.unfinished),
        (State::On, false, false)
    );
}

#[test]
fn enroll_without_sbctl_reads_as_a_sentence() {
    let (root, heard) = helper_answering("no-sbctl-enroll", "refused: sbctl isn't installed\n");
    let failure = RootHalf::at(root.clone()).enroll().unwrap_err();
    heard.join().unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        failure.error.msg,
        "Secure Boot wasn't turned on: sbctl isn't installed."
    );
}
