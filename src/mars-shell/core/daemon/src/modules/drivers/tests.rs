use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process;
use std::time::Duration;

use mars_pacman::fixtures;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::choice::PackageChange;
use super::facts::{Facts, Kept};
use super::firmware_gaps::addresses_missing_firmware;
use super::out_of_tree::any_alias_matches;
use super::page;
use super::places::Places;
use super::settling::Settling;
use super::trial_file::{OffReason, Trial, TrialStage, TrialState};
use super::trial_units::can_be_kept;
use super::{NoticeChange, TrialNotice, notice, trial_with_stage};
use crate::util::fingerprint_readers::KNOWN_READERS;

mod cards;
mod fixes;
mod listed;
mod offer_notes;
mod reports;

const BOOTED_AT: i64 = 1_765_000_000;
const DISPLAY: &str = "0x030000";
const DISPLAY_3D: &str = "0x030200";
const WIRELESS: &str = "0x028000";
const AUDIO: &str = "0x040300";
const LAPTOP_NVIDIA: &str = "0000:01:00.0";
const LAPTOP_INTEL: &str = "0000:00:02.0";

struct Machine {
    root: PathBuf,
}

impl Machine {
    fn new(name: &str) -> Machine {
        let root = env::temp_dir().join(format!("mars-drivers-{}-{name}", process::id()));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        let machine = Machine { root };
        machine.file("proc/stat", &format!("cpu 1 2 3\nbtime {BOOTED_AT}\n"));
        machine.file(
            "proc/cpuinfo",
            "vendor_id\t: GenuineIntel\nmodel name\t: Intel(R) Core(TM) Ultra 7 258V\n",
        );
        machine.file(
            "sys/kernel/security/lockdown",
            "[none] integrity confidentiality\n",
        );
        machine.file("var/lib/pacman/local/ALPM_DB_VERSION", "9\n");
        machine
    }

    fn file(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn pci(&self, address: &str, class: &str, id: (&str, &str), driver: Option<&str>) {
        let folder = format!("sys/bus/pci/devices/{address}");
        self.file(&format!("{folder}/class"), &format!("{class}\n"));
        self.file(&format!("{folder}/vendor"), &format!("0x{}\n", id.0));
        self.file(&format!("{folder}/device"), &format!("0x{}\n", id.1));
        let modalias = format!(
            "pci:v0000{}d0000{}sv00001234sd00005678bc{}sc{}i00\n",
            id.0.to_uppercase(),
            id.1.to_uppercase(),
            &class[2..4],
            &class[4..6],
        );
        self.file(&format!("{folder}/modalias"), &modalias);
        if let Some(driver) = driver {
            let target = self.root.join("sys/bus/pci/drivers").join(driver);
            fs::create_dir_all(&target).unwrap();
            symlink(&target, self.root.join(&folder).join("driver")).unwrap();
        }
    }

    fn kernel(&self, release: &str, package: &str) {
        self.unowned_kernel(release, package);
        self.file(
            &format!("var/lib/pacman/local/{package}-1.0-1/files"),
            &format!("%FILES%\nusr/\nusr/lib/modules/{release}/vmlinuz\n\n"),
        );
    }

    fn unowned_kernel(&self, release: &str, package: &str) {
        self.file(
            &format!("usr/lib/modules/{release}/pkgbase"),
            &format!("{package}\n"),
        );
        self.file(&format!("usr/lib/modules/{release}/vmlinuz"), "");
    }

    fn running(&self, release: &str, modules_alias: &str) {
        self.file("proc/sys/kernel/osrelease", &format!("{release}\n"));
        self.file(
            &format!("usr/lib/modules/{release}/modules.alias"),
            modules_alias,
        );
    }

    fn package(&self, name: &str, installed_at: i64) {
        self.package_at(name, "1.0-1", installed_at);
    }

    fn package_at(&self, name: &str, version: &str, installed_at: i64) {
        self.file(
            &format!("var/lib/pacman/local/{name}-{version}/desc"),
            &format!("%NAME%\n{name}\n\n%VERSION%\n{version}\n\n%INSTALLDATE%\n{installed_at}\n\n"),
        );
    }

    fn nvidia_580_from_the_aur(&self) {
        self.file(
            "var/lib/pacman/local/nvidia-580xx-dkms-580.1-1/desc",
            &format!(
                "%NAME%\nnvidia-580xx-dkms\n\n%VERSION%\n580.1-1\n\n%INSTALLDATE%\n{BOOTED_AT}\n\n\
                 %PROVIDES%\nNVIDIA-MODULE\nnvidia=580.1\n\n"
            ),
        );
    }

    fn loaded(&self, module: &str) {
        self.file(&format!("sys/module/{module}/version"), "620.73.04\n");
    }

    fn facts(&self) -> Facts {
        Facts::read(
            &Places::under(self.root.clone()),
            true,
            HashSet::new(),
            Kept::default(),
        )
    }

    fn page(&self) -> Value {
        page::page(&self.facts())
    }

    fn install(&self, device: &str, choice: &str) -> Vec<String> {
        match page::chosen(&self.facts(), device, choice).unwrap().change {
            Some(PackageChange::Install(names)) => names,
            other => panic!("{choice} on {device} installs nothing: {other:?}"),
        }
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn hybrid_laptop(name: &str, kernels: &[(&str, &str)]) -> Machine {
    let machine = Machine::new(name);
    machine.pci(LAPTOP_INTEL, DISPLAY, ("8086", "64a0"), Some("xe"));
    machine.pci(LAPTOP_NVIDIA, DISPLAY_3D, ("10de", "25a2"), Some("nouveau"));
    machine.pci(
        "0000:00:1f.3",
        AUDIO,
        ("8086", "a828"),
        Some("sof-audio-pci-intel-lnl"),
    );
    for (release, package) in kernels {
        machine.kernel(release, package);
    }
    machine.running(kernels[0].0, "");
    machine.package("intel-ucode", BOOTED_AT - 100);
    machine
}

fn device<'page>(page: &'page Value, id: &str) -> &'page Value {
    page["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["id"] == json!(id))
        .unwrap_or_else(|| panic!("no device {id} in {page}"))
}

fn choice<'page>(page: &'page Value, id: &str, choice: &str) -> &'page Value {
    device(page, id)["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|found| found["id"] == json!(choice))
        .unwrap_or_else(|| panic!("no choice {choice} on {id}"))
}

fn words(device: &Value) -> &str {
    device["card"]["text"].as_str().unwrap()
}

fn nvidia_id() -> String {
    format!("pci:{LAPTOP_NVIDIA}")
}

#[test]
fn a_turing_card_on_a_zen_kernel_offers_the_dkms_driver_recommended_with_a_battery_warning() {
    let machine = hybrid_laptop("zen", &[("7.3.6-zen1-1-zen", "linux-zen")]);
    let page = machine.page();
    let built_in = choice(&page, &nvidia_id(), "builtin");
    assert_eq!(built_in["in_use"], json!(true));
    assert_eq!(built_in["action"], Value::Null);
    let nvidia = choice(&page, &nvidia_id(), "nvidia");
    assert_eq!(nvidia["action"], json!("install"));
    assert_eq!(nvidia["recommended"], json!(true));
    assert_eq!(
        machine.install(&nvidia_id(), "nvidia"),
        [
            "nvidia-open-dkms",
            "linux-zen-headers",
            "libva-nvidia-driver"
        ]
    );
}

#[test]
fn prebuilt_modules_are_used_only_when_every_kernel_has_one() {
    let stock = hybrid_laptop(
        "stock",
        &[("7.3.6-arch1-1", "linux"), ("6.12.9-1-lts", "linux-lts")],
    );
    assert_eq!(
        stock.install(&nvidia_id(), "nvidia"),
        ["nvidia-open", "nvidia-open-lts", "libva-nvidia-driver"]
    );
    let mixed = hybrid_laptop(
        "mixed",
        &[
            ("7.3.6-arch1-1", "linux"),
            ("7.3.6-zen1-1-zen", "linux-zen"),
        ],
    );
    assert_eq!(
        mixed.install(&nvidia_id(), "nvidia"),
        [
            "nvidia-open-dkms",
            "linux-headers",
            "linux-zen-headers",
            "libva-nvidia-driver"
        ]
    );
}

#[test]
fn a_kernel_is_a_modules_folder_with_an_image_its_package_owns() {
    let machine = hybrid_laptop("owned", &[("7.3.6-arch1-1", "linux")]);
    machine.unowned_kernel("7.3.5-arch1-1", "linux");
    machine.unowned_kernel("7.3.6-zen1-1-zen", "linux-zen");
    machine.file("usr/lib/modules/6.12.9-1-lts/pkgbase", "linux-lts\n");
    assert_eq!(
        machine.install(&nvidia_id(), "nvidia"),
        ["nvidia-open", "libva-nvidia-driver"]
    );
}

#[test]
fn games_get_the_32_bit_driver_when_the_32_bit_loader_is_installed() {
    let machine = hybrid_laptop("lib32", &[("7.3.6-arch1-1", "linux")]);
    machine.package("lib32-vulkan-icd-loader", BOOTED_AT - 100);
    assert_eq!(
        machine.install(&nvidia_id(), "nvidia"),
        ["nvidia-open", "libva-nvidia-driver", "lib32-nvidia-utils"]
    );
}

#[test]
fn a_locked_down_system_can_not_take_unsigned_drivers() {
    let machine = hybrid_laptop("locked", &[("7.3.6-arch1-1", "linux")]);
    machine.file(
        "sys/kernel/security/lockdown",
        "none [integrity] confidentiality\n",
    );
    let page = machine.page();
    let nvidia = choice(&page, &nvidia_id(), "nvidia");
    assert_eq!(
        nvidia["unavailable"],
        json!("This computer only starts signed drivers")
    );
    let refused = page::chosen(&machine.facts(), &nvidia_id(), "nvidia").unwrap();
    assert!(refused.unavailable.is_some());
}

#[test]
fn a_card_older_than_turing_says_why_and_offers_nothing() {
    let machine = Machine::new("pascal");
    machine.pci(LAPTOP_NVIDIA, DISPLAY, ("10de", "1c8d"), Some("nouveau"));
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    let page = machine.page();
    let card = device(&page, &nvidia_id());
    assert_eq!(card["choices"], json!([]));
    assert!(words(card).contains("no longer"));
    assert_eq!(card["module"], json!("nouveau"));
}

#[test]
fn a_driver_installed_since_boot_and_not_loaded_waits_for_a_restart() {
    let machine = hybrid_laptop("restart", &[("7.3.6-arch1-1", "linux")]);
    machine.package("nvidia-open", BOOTED_AT + 60);
    machine.package("libva-nvidia-driver", BOOTED_AT + 60);
    let page = machine.page();
    let nvidia = choice(&page, &nvidia_id(), "nvidia");
    assert_eq!(nvidia["action"], json!("remove"));
    assert_eq!(
        choice(&page, &nvidia_id(), "builtin")["action"],
        json!("use")
    );
    let going_back = page::chosen(&machine.facts(), &nvidia_id(), "builtin").unwrap();
    assert_eq!(
        going_back.change,
        Some(PackageChange::Remove(vec![
            "nvidia-open".to_string(),
            "libva-nvidia-driver".to_string(),
        ]))
    );
}

#[test]
fn a_driver_still_loaded_after_its_removal_waits_for_a_restart_to_finish() {
    let machine = hybrid_laptop("finish", &[("7.3.6-arch1-1", "linux")]);
    machine.loaded("nvidia");
    let page = machine.page();
    assert_eq!(
        choice(&page, &nvidia_id(), "nvidia")["restart"],
        json!("to_finish")
    );
}

fn trying_nvidia(name: &str, bound_to: &str, boots: u32) -> Machine {
    let machine = Machine::new(name);
    machine.pci(LAPTOP_NVIDIA, DISPLAY, ("10de", "2684"), Some(bound_to));
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.package("nvidia-open", BOOTED_AT - 60);
    machine.loaded(bound_to);
    machine.file(
        "var/lib/mars-drivers/trial",
        &format!(
            "device={LAPTOP_NVIDIA}\nto=nvidia\nfrom=nouveau\npackages=nvidia-open\n\
             started=1765000000\nboots={boots}\n"
        ),
    );
    machine
}

fn trial_stage(machine: &Machine) -> Option<TrialStage> {
    trial_with_stage(&Places::under(machine.root.clone())).1
}

#[test]
fn a_tried_driver_that_drives_the_card_after_the_restart_can_be_kept() {
    let machine = trying_nvidia("trial", "nvidia", 1);
    let page = machine.page();
    assert_eq!(choice(&page, &nvidia_id(), "nvidia")["in_use"], json!(true));
    let stage = trial_stage(&machine);
    assert_eq!(stage, Some(TrialStage::Running));
    let note = notice::trial_note(TrialStage::Running).unwrap();
    assert_eq!(
        note["actions"],
        json!([["keep", "Keep"], ["back", "Go back"]])
    );
    assert!(can_be_kept(stage).is_ok());
}

#[test]
fn a_driver_installed_and_not_restarted_into_asks_nothing_yet() {
    for bound_to in ["nouveau", "nvidia"] {
        let machine = trying_nvidia("trial-to-restart", bound_to, 0);
        let stage = trial_stage(&machine);
        assert_eq!(stage, Some(TrialStage::ToRestart));
        assert_eq!(stage.and_then(notice::trial_note), None);
        assert_eq!(can_be_kept(stage).unwrap_err().code, "refused");
    }
}

#[test]
fn a_tried_driver_that_does_not_drive_the_card_after_the_restart_did_not_start() {
    let machine = trying_nvidia("trial-not-running", "nouveau", 1);
    let stage = trial_stage(&machine);
    assert_eq!(stage, Some(TrialStage::NotRunning));
    let note = notice::trial_note(TrialStage::NotRunning).unwrap();
    assert_eq!(note["actions"], json!([["back", "Go back"]]));
    assert_eq!(can_be_kept(stage).unwrap_err().code, "refused");
}

#[test]
fn the_trial_notice_waits_for_the_restart_and_leaves_when_a_new_trial_begins() {
    let trial_started_at = |started: i64| Trial {
        address: LAPTOP_NVIDIA.to_string(),
        to: "nvidia".to_string(),
        from: "nouveau".to_string(),
        boots: 0,
        started,
    };
    let (first, second) = (trial_started_at(1), trial_started_at(2));
    let mut notice = TrialNotice::default();
    assert_eq!(
        notice.change(Some(&first), Some(TrialStage::ToRestart)),
        None
    );
    let posted = notice.change(Some(&first), Some(TrialStage::NotRunning));
    assert!(matches!(posted, Some(NoticeChange::Post(_))));
    assert_eq!(
        notice.change(Some(&first), Some(TrialStage::NotRunning)),
        None
    );
    assert_eq!(
        notice.change(Some(&second), Some(TrialStage::ToRestart)),
        Some(NoticeChange::Withdraw)
    );
    assert_eq!(notice.change(None, None), None);
}

#[test]
fn a_driver_that_starts_late_replaces_the_notice_that_said_it_did_not() {
    let trial = Trial {
        address: LAPTOP_NVIDIA.to_string(),
        to: "nvidia".to_string(),
        from: "nouveau".to_string(),
        boots: 1,
        started: 1,
    };
    let mut notice = TrialNotice::default();
    let first = notice.change(Some(&trial), Some(TrialStage::NotRunning));
    let late = notice.change(Some(&trial), Some(TrialStage::Running));
    assert!(matches!(late, Some(NoticeChange::Post(_))));
    assert_ne!(first, late);
}

#[test]
fn trial_files_are_key_value_lines_and_incomplete_ones_are_no_trial() {
    let trial = Trial::parse("device=0000:01:00.0\nto=nvidia\nfrom=\nboots=0\nstarted=5\nnew=x\n");
    assert_eq!(trial.unwrap().from, "");
    assert_eq!(
        Trial::parse("device=0000:01:00.0\nto=nvidia\nboots=0\n"),
        None
    );
    let folder = env::temp_dir().join(format!("mars-drivers-{}-off", process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("off"),
        "why=no_module\nkernel=7.3.6-zen1-1-zen\nat=9\n",
    )
    .unwrap();
    let state = TrialState::read(&folder);
    fs::remove_dir_all(&folder).unwrap();
    let off = state.off.unwrap();
    assert_eq!(off.why, OffReason::NoModule);
    assert_eq!(off.kernel.as_deref(), Some("7.3.6-zen1-1-zen"));
    assert_eq!(state.trial, None);
}

#[test]
fn a_broadcom_chip_no_kernel_driver_takes_is_offered_broadcoms_driver() {
    let machine = Machine::new("wl");
    machine.pci("0000:02:00.0", WIRELESS, ("14e4", "4331"), None);
    machine.kernel("7.3.6-zen1-1-zen", "linux-zen");
    machine.running(
        "7.3.6-zen1-1-zen",
        "alias pci:v00008086d*sv*sd*bc02sc80i* iwlwifi\n",
    );
    let page = machine.page();
    let wl = choice(&page, "pci:0000:02:00.0", "wl");
    assert_eq!(wl["action"], json!("install"));
    assert_eq!(device(&page, "pci:0000:02:00.0")["module"], Value::Null);
    assert_eq!(
        machine.install("pci:0000:02:00.0", "wl"),
        ["broadcom-wl-dkms", "linux-zen-headers"]
    );
}

#[test]
fn a_broadcom_chip_the_kernel_has_a_driver_for_is_left_alone() {
    let machine = Machine::new("brcmfmac");
    machine.pci("0000:02:00.0", WIRELESS, ("14e4", "4433"), None);
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running(
        "7.3.6-arch1-1",
        "alias pci:v000014E4d00004433sv*sd*bc02sc80i* brcmfmac\n",
    );
    let page = machine.page();
    assert_eq!(device(&page, "pci:0000:02:00.0")["choices"], json!([]));
}

#[test]
fn a_bcm4360_behind_the_bus_bridge_still_needs_broadcoms_driver() {
    let machine = Machine::new("bcm4360");
    machine.pci(
        "0000:02:00.0",
        WIRELESS,
        ("14e4", "43a0"),
        Some("bcma-pci-bridge"),
    );
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    assert_eq!(machine.install("pci:0000:02:00.0", "wl"), ["broadcom-wl"]);
}

#[test]
fn an_intel_machine_has_nothing_to_offer_and_says_so() {
    let machine = Machine::new("intel");
    machine.pci(LAPTOP_INTEL, DISPLAY, ("8086", "64a0"), Some("xe"));
    machine.pci("0000:00:14.3", WIRELESS, ("8086", "a840"), Some("iwlwifi"));
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.package("intel-ucode", BOOTED_AT - 100);
    let page = machine.page();
    assert_eq!(kinds(&page), ["graphics", "network", "processor"]);
    let listed = page["devices"].as_array().unwrap();
    assert!(listed.iter().all(|device| device["card"] == Value::Null));
    assert_eq!(
        device(&page, "pci:0000:00:14.3")["module"],
        json!("iwlwifi")
    );
    assert_eq!(device(&page, "cpu")["module"], json!("intel-ucode"));
}

#[test]
fn missing_microcode_is_offered_for_the_processors_maker() {
    let machine = Machine::new("ucode");
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    assert_eq!(machine.install("cpu", "microcode"), ["intel-ucode"]);
}

#[test]
fn a_device_that_failed_to_load_its_firmware_this_boot_is_named_by_address() {
    let lines = "iwlwifi 0000:00:14.3: Direct firmware load for iwlwifi-bz-b0-fm-c0-101.ucode \
                 failed with error -2\n\
                 snd_hda_intel 0000:00:1f.3: enabling device\n";
    assert_eq!(
        addresses_missing_firmware(lines),
        HashSet::from(["0000:00:14.3".to_string()])
    );
}

#[test]
fn module_aliases_match_with_stars_and_question_marks() {
    let aliases = "# Aliases extracted from modules themselves.\n\
                   alias pci:v000014E4d00004433sv*sd*bc02sc80i* brcmfmac\n\
                   alias pci:v00008086d0000A84?sv*sd*bc*sc*i* iwlwifi\n";
    assert!(any_alias_matches(
        aliases,
        "pci:v00008086d0000A840sv00008086sd00000094bc02sc80i00"
    ));
    assert!(any_alias_matches(
        aliases,
        "pci:v000014E4d00004433sv0sd0bc02sc80i00"
    ));
    assert!(!any_alias_matches(
        aliases,
        "pci:v000014E4d000043A0sv0sd0bc02sc80i00"
    ));
    assert!(!any_alias_matches(aliases, ""));
}

const EGIS: &str = "usb:1c7a:05a5";
const EGIS_PACKAGE: &str = "libfprint-egismoc-sdcp";
const FETCHED_CATALOG: &str = "home/.local/state/mars/store/drivers-v1.toml";
const SHIPPED_CATALOG: &str = "usr/share/mars/store/drivers.toml";
const EXTRA_DB: &str = "var/lib/pacman/sync/extra.db";
const MULTIMEDIA: &str = "0x048000";
const IPU: &str = "0000:00:05.0";

fn egis_entry(id: &str) -> String {
    format!(
        "[[driver]]\nid = \"{id}\"\nkind = \"fingerprint\"\nname = \"Egis fingerprint reader\"\n\
         usb = [\"1c7a:05a5\"]\npackages = [\"{EGIS_PACKAGE}\"]\nreplaces = [\"libfprint\"]\n\
         stock = \"libfprint\"\nwhy = \"https://example.com/egis\"\nfrom = \"mars\"\n"
    )
}

fn egis_entry_from(id: &str, stock_from: &str) -> String {
    format!("{}stock_from = \"{stock_from}\"\n", egis_entry(id))
}

fn camera_entry(id: &str, devices: &str, module: &str) -> String {
    camera_entry_bringing(id, devices, module, "mars-camera")
}

fn camera_entry_bringing(id: &str, devices: &str, module: &str, offered: &str) -> String {
    format!(
        "[[driver]]\nid = \"{id}\"\nkind = \"camera\"\nname = \"Intel camera\"\n{devices}\n\
         packages = [\"mars-camera\"]\nstock = \"module\"\nmodule = \"{module}\"\n\
         offered_module = \"{offered}\"\nwhy = \"https://example.com/{id}\"\nfrom = \"mars\"\n"
    )
}

impl Machine {
    fn usb(&self, name: &str, vendor: &str, product: &str) {
        self.file(
            &format!("sys/bus/usb/devices/{name}/idVendor"),
            &format!("{vendor}\n"),
        );
        self.file(
            &format!("sys/bus/usb/devices/{name}/idProduct"),
            &format!("{product}\n"),
        );
    }

    fn usb_interface(&self, device: &str, interface: &str, driver: Option<&str>) {
        let folder = format!("sys/bus/usb/devices/{device}/{device}:{interface}");
        self.file(&format!("{folder}/bInterfaceClass"), "0e\n");
        if let Some(driver) = driver {
            let target = self.root.join("sys/bus/usb/drivers").join(driver);
            fs::create_dir_all(&target).unwrap();
            symlink(&target, self.root.join(&folder).join("driver")).unwrap();
        }
    }

    fn acpi(&self, name: &str, hid: &str, status: &str) {
        self.file(
            &format!("sys/bus/acpi/devices/{name}/hid"),
            &format!("{hid}\n"),
        );
        self.file(
            &format!("sys/bus/acpi/devices/{name}/status"),
            &format!("{status}\n"),
        );
    }

    fn known_readers(&self, supported: bool) {
        let heading = if supported {
            "# Supported by libfprint driver egismoc"
        } else {
            "# Known unsupported devices"
        };
        self.file(
            KNOWN_READERS,
            &format!("{heading}\nusb:v1C7Ap05A5*\n ID_AUTOSUSPEND=1\n"),
        );
    }

    fn catalog(&self, path: &str, serial: u64, drivers: &[String]) {
        self.file(
            path,
            &format!("version = 1\nserial = {serial}\n{}", drivers.concat()),
        );
    }

    fn repo(&self, packages: &[(&str, &str)]) {
        let path = self.root.join(EXTRA_DB);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, fixtures::sync_db(packages)).unwrap();
    }

    fn change(&self, device: &str, choice: &str) -> Option<PackageChange> {
        page::chosen(&self.facts(), device, choice).unwrap().change
    }
}

fn reader_laptop(name: &str, supported: bool) -> Machine {
    let machine = Machine::new(name);
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.package("intel-ucode", BOOTED_AT - 100);
    machine.usb("3-6", "1c7a", "05a5");
    machine.usb_interface("3-6", "1.0", None);
    machine.usb("1-1", "046d", "c52b");
    machine.known_readers(supported);
    machine.catalog(SHIPPED_CATALOG, 100, &[egis_entry("egis-sdcp")]);
    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("libfprint", "1.94.100-2")]);
    machine
}

fn camera_machine(name: &str) -> Machine {
    let machine = Machine::new(name);
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.repo(&[("mars-camera", "1.0-1")]);
    machine
}

fn kinds(page: &Value) -> Vec<String> {
    let mut kinds: Vec<String> = page["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|device| device["kind"].as_str().unwrap().to_string())
        .collect();
    kinds.dedup();
    kinds
}

fn ids_of(page: &Value, id: &str) -> usize {
    page["devices"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|device| device["id"] == json!(id))
        .count()
}

#[test]
fn a_reader_the_standard_driver_lacks_is_offered_the_catalogs_driver() {
    let machine = reader_laptop("egis-needed", false);
    let page = machine.page();
    assert_eq!(kinds(&page), ["fingerprint", "processor"]);
    let reader = device(&page, EGIS);
    assert_eq!(reader["name"], json!("Egis fingerprint reader"));
    assert_eq!(reader["module"], Value::Null);
    let offered = choice(&page, EGIS, "egis-sdcp");
    assert_eq!(offered["action"], json!("install"));
    assert_eq!(offered["recommended"], json!(true));
    assert_eq!(offered["installed"], json!(false));
    assert_eq!(choice(&page, EGIS, "builtin")["action"], Value::Null);
    assert_eq!(machine.install(EGIS, "egis-sdcp"), [EGIS_PACKAGE]);
}

#[test]
fn a_reader_the_installed_libfprints_list_supports_is_not_offered() {
    let machine = reader_laptop("egis-stock", true);
    assert_eq!(kinds(&machine.page()), ["processor"]);
}

#[test]
fn a_driver_whose_packages_are_not_in_a_repository_is_not_offered() {
    let machine = reader_laptop("egis-not-in-repo", false);
    machine.repo(&[("libfprint", "1.94.100-2")]);
    assert_eq!(kinds(&machine.page()), ["processor"]);
}

#[test]
fn an_installed_driver_is_in_use_and_going_back_installs_the_standard_one() {
    let machine = reader_laptop("egis-in-use", false);
    machine.package(EGIS_PACKAGE, BOOTED_AT - 60);
    let page = machine.page();
    assert_eq!(device(&page, EGIS)["module"], json!(EGIS_PACKAGE));
    let ours = choice(&page, EGIS, "egis-sdcp");
    assert_eq!(ours["in_use"], json!(true));
    assert_eq!(ours["action"], json!("remove"));
    assert_eq!(ours["restart"], json!("none"));
    let builtin = choice(&page, EGIS, "builtin");
    assert_eq!(builtin["action"], json!("use"));
    assert_eq!(builtin["recommended"], json!(false));
    let back = Some(PackageChange::Install(vec!["libfprint".to_string()]));
    assert_eq!(machine.change(EGIS, "egis-sdcp"), back);
    assert_eq!(machine.change(EGIS, "builtin"), back);
}

#[test]
fn an_installed_driver_without_stock_from_is_never_retired_by_its_own_reader_list() {
    let machine = reader_laptop("egis-own-list", true);
    machine.package(EGIS_PACKAGE, BOOTED_AT - 60);
    let page = machine.page();
    assert_eq!(choice(&page, EGIS, "egis-sdcp")["recommended"], json!(true));
    assert_eq!(choice(&page, EGIS, "builtin")["recommended"], json!(false));
}

#[test]
fn an_installed_driver_is_retired_once_the_repos_stock_package_reaches_stock_from() {
    let machine = reader_laptop("egis-retired", true);
    machine.package(EGIS_PACKAGE, BOOTED_AT - 60);
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[egis_entry_from("egis-sdcp", "1.96.0")],
    );
    let page = machine.page();
    assert_eq!(choice(&page, EGIS, "builtin")["recommended"], json!(false));

    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("libfprint", "1.96.0-1")]);
    let page = machine.page();
    let builtin = choice(&page, EGIS, "builtin");
    assert_eq!(builtin["recommended"], json!(true));
    assert_eq!(builtin["action"], json!("use"));
    assert!(words(device(&page, EGIS)).contains("supports this reader by itself now"));
    assert_eq!(builtin["installed"], json!(false));
    let ours = choice(&page, EGIS, "egis-sdcp");
    assert_eq!(ours["recommended"], json!(false));
    assert_eq!(ours["action"], json!("remove"));
}

#[test]
fn the_standard_driver_is_installed_only_when_everything_it_replaces_is() {
    let machine = reader_laptop("egis-two-replaced", false);
    let two = egis_entry("egis-sdcp").replace(
        "replaces = [\"libfprint\"]",
        "replaces = [\"libfprint\", \"libfprint-tools\"]",
    );
    machine.catalog(SHIPPED_CATALOG, 100, &[two]);
    machine.package("libfprint", BOOTED_AT - 600);
    assert_eq!(
        choice(&machine.page(), EGIS, "builtin")["installed"],
        json!(false)
    );
    machine.package("libfprint-tools", BOOTED_AT - 600);
    assert_eq!(
        choice(&machine.page(), EGIS, "builtin")["installed"],
        json!(true)
    );
}

#[test]
fn a_reader_the_next_update_of_the_standard_driver_supports_is_offered_nothing() {
    let machine = reader_laptop("egis-update-first", false);
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[egis_entry_from("egis-sdcp", "1.96.0")],
    );
    machine.package_at("libfprint", "1.94.100-2", BOOTED_AT - 600);
    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("libfprint", "1.96.0-1")]);
    let page = machine.page();
    let reader = device(&page, EGIS);
    assert!(words(reader).contains("next system update"));
    assert_eq!(reader["choices"], json!([]));
    assert!(page::chosen(&machine.facts(), EGIS, "egis-sdcp").is_none());

    let updated = reader_laptop("egis-updated", false);
    updated.catalog(
        SHIPPED_CATALOG,
        100,
        &[egis_entry_from("egis-sdcp", "1.96.0")],
    );
    updated.package_at("libfprint", "1.96.0-1", BOOTED_AT - 600);
    updated.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("libfprint", "1.96.0-1")]);
    assert_eq!(kinds(&updated.page()), ["processor"]);
}

#[test]
fn a_partly_installed_driver_offers_to_install_the_rest() {
    let machine = reader_laptop("egis-partly", false);
    let two = egis_entry("egis-two").replace(
        &format!("packages = [\"{EGIS_PACKAGE}\"]"),
        &format!("packages = [\"{EGIS_PACKAGE}\", \"egis-firmware\"]"),
    );
    machine.catalog(SHIPPED_CATALOG, 100, &[two]);
    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1"), ("egis-firmware", "1-1")]);
    machine.package(EGIS_PACKAGE, BOOTED_AT - 60);
    let page = machine.page();
    let offered = choice(&page, EGIS, "egis-two");
    assert_eq!(offered["installed"], json!(false));
    assert_eq!(offered["in_use"], json!(false));
    assert_eq!(offered["action"], json!("install"));
    assert_eq!(device(&page, EGIS)["module"], Value::Null);
    assert_eq!(machine.install(EGIS, "egis-two"), ["egis-firmware"]);
}

#[test]
fn a_catalog_entry_for_hardware_that_is_not_here_lists_nothing() {
    let machine = Machine::new("egis-absent");
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.usb("1-1", "046d", "c52b");
    machine.known_readers(false);
    machine.catalog(SHIPPED_CATALOG, 100, &[egis_entry("egis-sdcp")]);
    machine.repo(&[(EGIS_PACKAGE, "1.94.100-1")]);
    assert_eq!(kinds(&machine.page()), ["processor"]);
}

#[test]
fn a_newer_catalog_that_does_not_pass_falls_back_to_the_other() {
    let machine = reader_laptop("egis-bad", false);
    machine.file(
        FETCHED_CATALOG,
        &format!("serial = 200\n{}", egis_entry("egis-refused")),
    );
    let page = machine.page();
    choice(&page, EGIS, "egis-sdcp");
    assert!(page::chosen(&machine.facts(), EGIS, "egis-refused").is_none());

    machine.file(FETCHED_CATALOG, "[[driver]\n");
    choice(&machine.page(), EGIS, "egis-sdcp");
}

#[test]
fn an_entry_the_reader_can_not_use_is_skipped_and_the_rest_stand() {
    let machine = reader_laptop("egis-skipped", false);
    let toaster = egis_entry("toaster")
        .replace("kind = \"fingerprint\"", "kind = \"toaster\"")
        .replace("1c7a:05a5", "046d:c52b");
    machine.catalog(FETCHED_CATALOG, 200, &[toaster, egis_entry("egis-fetched")]);
    choice(&machine.page(), EGIS, "egis-fetched");
}

#[test]
fn entries_of_kinds_the_page_does_not_list_are_skipped() {
    let machine = reader_laptop("egis-other-kind", false);
    let sound = "[[driver]]\nid = \"mouse-sound\"\nkind = \"sound\"\nname = \"Mouse\"\n\
                 usb = [\"046d:c52b\"]\npackages = [\"mouse-sound\"]\nstock = \"module\"\n\
                 module = \"snd-usb-audio\"\noffered_module = \"mouse-sound\"\n\
                 why = \"https://example.com/mouse\"\n\
                 from = \"mars\"\n";
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[egis_entry("egis-sdcp"), sound.to_string()],
    );
    let page = machine.page();
    assert_eq!(kinds(&page), ["fingerprint", "processor"]);
    let ids: Vec<&Value> = device(&page, EGIS)["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|choice| &choice["id"])
        .collect();
    assert_eq!(ids, [&json!("builtin"), &json!("egis-sdcp")]);
}

#[test]
fn the_catalog_with_the_higher_serial_wins() {
    let machine = reader_laptop("egis-newest", false);
    machine.catalog(FETCHED_CATALOG, 200, &[egis_entry("egis-fetched")]);
    let page = machine.page();
    choice(&page, EGIS, "egis-fetched");
    assert!(page::chosen(&machine.facts(), EGIS, "egis-sdcp").is_none());

    machine.catalog(SHIPPED_CATALOG, 300, &[egis_entry("egis-shipped")]);
    let page = machine.page();
    choice(&page, EGIS, "egis-shipped");
    assert!(page::chosen(&machine.facts(), EGIS, "egis-fetched").is_none());
}

#[test]
fn a_present_camera_sensor_without_a_driver_is_offered_one() {
    let machine = camera_machine("camera");
    machine.acpi("OVTI08F4:00", "OVTI08F4", "15");
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[camera_entry("ipu7", "acpi = [\"OVTI08F4\"]", "ov08x40")],
    );
    let page = machine.page();
    assert_eq!(kinds(&page), ["camera", "processor"]);
    let ipu = choice(&page, "acpi:OVTI08F4", "ipu7");
    assert_eq!(ipu["action"], json!("install"));
    assert_eq!(ipu["restart"], json!("none"));
    assert_eq!(
        choice(&page, "acpi:OVTI08F4", "builtin")["label"],
        json!("Built-in driver")
    );
    assert_eq!(device(&page, "acpi:OVTI08F4")["module"], Value::Null);
}

#[test]
fn an_acpi_device_whose_status_says_absent_is_not_listed() {
    let machine = camera_machine("camera-absent");
    machine.acpi("OVTI01A5:00", "OVTI01A5", "0");
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[camera_entry(
            "ipu7-other",
            "acpi = [\"OVTI01A5\"]",
            "ov01a10",
        )],
    );
    let page = machine.page();
    assert_eq!(kinds(&page), ["processor"]);
    assert!(page::chosen(&machine.facts(), "acpi:OVTI01A5", "ipu7-other").is_none());
}

#[test]
fn a_pci_function_the_catalog_names_is_offered_its_driver_until_the_stock_module_binds() {
    let machine = camera_machine("camera-pci");
    machine.pci(IPU, MULTIMEDIA, ("8086", "645d"), Some("intel-ipu6"));
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[camera_entry("ipu7", "pci = [\"8086:645d\"]", "intel-ipu7")],
    );
    let id = format!("pci:{IPU}");
    let page = machine.page();
    assert_eq!(kinds(&page), ["camera", "processor"]);
    assert_eq!(choice(&page, &id, "ipu7")["action"], json!("install"));
    assert_eq!(device(&page, &id)["module"], json!("intel-ipu6"));

    let bound = camera_machine("camera-pci-stock");
    bound.pci(IPU, MULTIMEDIA, ("8086", "645d"), Some("intel_ipu7"));
    bound.catalog(
        SHIPPED_CATALOG,
        100,
        &[camera_entry("ipu7", "pci = [\"8086:645d\"]", "intel-ipu7")],
    );
    let page = bound.page();
    assert_eq!(kinds(&page), ["camera", "processor"]);
    assert_eq!(device(&page, &id)["card"], Value::Null);
}

#[test]
fn a_pci_function_already_in_a_group_is_not_listed_twice() {
    let machine = camera_machine("camera-grouped");
    machine.pci(
        "0000:00:1f.3",
        AUDIO,
        ("8086", "a828"),
        Some("sof-audio-pci-intel-lnl"),
    );
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[camera_entry("odd", "pci = [\"8086:a828\"]", "uvcvideo")],
    );
    let page = machine.page();
    assert_eq!(kinds(&page), ["sound", "processor"]);
    assert_eq!(ids_of(&page, "pci:0000:00:1f.3"), 1);
}

#[test]
fn a_usb_camera_is_covered_only_when_the_stock_module_binds_one_of_its_interfaces() {
    let entry = camera_entry("usb-cam", "usb = [\"04f2:b7b6\"]", "uvcvideo");
    let other_module = camera_machine("usb-cam-audio");
    other_module.usb("1-4", "04f2", "b7b6");
    other_module.usb_interface("1-4", "1.0", Some("snd-usb-audio"));
    other_module.usb_interface("1-4", "1.1", None);
    other_module.catalog(SHIPPED_CATALOG, 100, std::slice::from_ref(&entry));
    let page = other_module.page();
    assert_eq!(
        choice(&page, "usb:04f2:b7b6", "usb-cam")["action"],
        json!("install")
    );
    assert_eq!(device(&page, "usb:04f2:b7b6")["module"], Value::Null);

    let stock = camera_machine("usb-cam-uvc");
    stock.usb("1-4", "04f2", "b7b6");
    stock.usb_interface("1-4", "1.0", Some("snd-usb-audio"));
    stock.usb_interface("1-4", "1.1", Some("uvcvideo"));
    stock.catalog(SHIPPED_CATALOG, 100, &[entry]);
    assert_eq!(kinds(&stock.page()), ["processor"]);
}

#[test]
fn a_usb_camera_driver_is_in_use_once_the_module_it_brings_binds() {
    let entry = camera_entry_bringing("usb-cam", "usb = [\"04f2:b7b6\"]", "uvcvideo", "ipu-usb");
    let waiting = camera_machine("usb-cam-waiting");
    waiting.usb("1-4", "04f2", "b7b6");
    waiting.usb_interface("1-4", "1.0", Some("snd-usb-audio"));
    waiting.usb_interface("1-4", "1.1", None);
    waiting.package("mars-camera", BOOTED_AT + 60);
    waiting.catalog(SHIPPED_CATALOG, 100, std::slice::from_ref(&entry));
    let page = waiting.page();
    let ours = choice(&page, "usb:04f2:b7b6", "usb-cam");
    assert_eq!(ours["restart"], json!("to_use"));
    assert_eq!(ours["in_use"], json!(false));

    let bound = camera_machine("usb-cam-bound");
    bound.usb("1-4", "04f2", "b7b6");
    bound.usb_interface("1-4", "1.0", Some("snd-usb-audio"));
    bound.usb_interface("1-4", "1.1", Some("ipu_usb"));
    bound.package("mars-camera", BOOTED_AT + 60);
    bound.catalog(SHIPPED_CATALOG, 100, std::slice::from_ref(&entry));
    let page = bound.page();
    let ours = choice(&page, "usb:04f2:b7b6", "usb-cam");
    assert_eq!(ours["restart"], json!("none"));
    assert_eq!(ours["in_use"], json!(true));
    assert_eq!(
        choice(&page, "usb:04f2:b7b6", "builtin")["in_use"],
        json!(false)
    );

    let removed = camera_machine("usb-cam-removed");
    removed.usb("1-4", "04f2", "b7b6");
    removed.usb_interface("1-4", "1.0", Some("snd-usb-audio"));
    removed.usb_interface("1-4", "1.1", Some("ipu-usb"));
    removed.catalog(SHIPPED_CATALOG, 100, &[entry]);
    let page = removed.page();
    let ours = choice(&page, "usb:04f2:b7b6", "usb-cam");
    assert_eq!(ours["restart"], json!("to_finish"));
    assert_eq!(ours["action"], json!("install"));
}

#[test]
fn the_built_in_camera_driver_is_in_use_while_the_stock_module_is_bound() {
    let machine = camera_machine("camera-stock-bound");
    machine.pci(IPU, MULTIMEDIA, ("8086", "645d"), Some("intel-ipu6"));
    machine.package("mars-camera", BOOTED_AT + 60);
    machine.catalog(
        SHIPPED_CATALOG,
        100,
        &[camera_entry_bringing(
            "ipu7",
            "pci = [\"8086:645d\"]",
            "intel-ipu6",
            "intel-ipu7",
        )],
    );
    let id = format!("pci:{IPU}");
    let page = machine.page();
    assert_eq!(choice(&page, &id, "builtin")["in_use"], json!(true));
    let ours = choice(&page, &id, "ipu7");
    assert_eq!(ours["in_use"], json!(false));
    assert_eq!(ours["restart"], json!("to_use"));
}

#[test]
fn device_changes_settle_for_half_a_second_but_never_wait_past_three() {
    let start = Instant::now();
    let first = Settling::after_change(None, start);
    assert_eq!(first.until, start + Duration::from_millis(500));
    let mut settling = first;
    for step in 1..=10 {
        settling =
            Settling::after_change(Some(settling), start + Duration::from_millis(400 * step));
    }
    assert_eq!(settling.until, start + Duration::from_secs(3));
}
