use super::super::trial_units::can_be_tried_again;
use super::*;

const TRIAL: &str = "var/lib/mars-drivers/trial";
const OFF: &str = "var/lib/mars-drivers/off";

fn laptop_with_nvidia(name: &str, bound_to: &str) -> Machine {
    let machine = Machine::new(name);
    machine.pci(LAPTOP_INTEL, DISPLAY, ("8086", "64a0"), Some("xe"));
    machine.pci(LAPTOP_NVIDIA, DISPLAY_3D, ("10de", "25a2"), Some(bound_to));
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.file("sys/class/power_supply/BAT1/type", "Battery\n");
    machine.file("sys/class/power_supply/BAT1/capacity", "80\n");
    machine.panel(LAPTOP_INTEL, "card1", "connected");
    machine.panel(LAPTOP_NVIDIA, "card0", "disconnected");
    machine
}

impl Machine {
    fn panel(&self, address: &str, card: &str, status: &str) {
        self.file(
            &format!("sys/bus/pci/devices/{address}/drm/{card}/{card}-eDP-1/status"),
            &format!("{status}\n"),
        );
    }

    fn trial(&self, boots: u32) {
        self.file(
            TRIAL,
            &format!(
                "device={LAPTOP_NVIDIA}\nto=nvidia\nfrom=nouveau\npackages=nvidia-open\n\
                 started=1765000000\nboots={boots}\n"
            ),
        );
    }

    fn off(&self, why: &str) {
        self.file(OFF, &format!("why={why}\nkernel=7.3.7-arch1-1\nat=1\n"));
    }

    fn sleeps(&self, address: &str, status: &str) {
        self.file(
            &format!("sys/bus/pci/devices/{address}/power/runtime_status"),
            &format!("{status}\n"),
        );
    }

    fn card(&self) -> (String, String, Vec<String>) {
        let page = self.page();
        let card = device(&page, &nvidia_id());
        let actions = card["card"]["actions"].as_array().unwrap();
        (
            words(card).to_string(),
            card["card"]["note"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            actions
                .iter()
                .map(|action| {
                    let choice = action["choice"].as_str().unwrap_or_default();
                    format!("{} {choice}", action["do"].as_str().unwrap())
                        .trim()
                        .to_string()
                })
                .collect(),
        )
    }
}

#[test]
fn a_card_on_the_built_in_driver_is_offered_nvidias_and_says_which_chip_keeps_the_desktop() {
    let machine = laptop_with_nvidia("card-offer", "nouveau");
    let (text, note, actions) = machine.card();
    assert!(text.contains("go back at any time"));
    assert!(note.contains("stays on the Intel chip"));
    assert_eq!(actions, ["change nvidia"]);
    let page = machine.page();
    assert_eq!(
        device(&page, &format!("pci:{LAPTOP_INTEL}"))["about"],
        json!("Graphics, runs the desktop")
    );
}

#[test]
fn the_desktop_note_goes_when_the_panel_hangs_on_nvidias_card() {
    let machine = laptop_with_nvidia("card-mux", "nouveau");
    machine.panel(LAPTOP_INTEL, "card1", "disconnected");
    machine.panel(LAPTOP_NVIDIA, "card0", "connected");
    assert_eq!(machine.card().1, "");
}

#[test]
fn every_step_of_a_trial_has_its_own_card() {
    let machine = laptop_with_nvidia("card-ready", "nouveau");
    machine.package("nvidia-open", BOOTED_AT + 60);
    machine.trial(0);
    let (text, note, actions) = machine.card();
    assert!(text.contains("Restart to try it"), "{text}");
    assert!(note.contains("power button"));
    assert_eq!(actions, ["change builtin", "restart"]);

    let trying = laptop_with_nvidia("card-trying", "nvidia");
    trying.package("nvidia-open", BOOTED_AT - 60);
    trying.trial(1);
    let (text, _, actions) = trying.card();
    assert!(text.contains("Does everything look right?"));
    assert_eq!(actions, ["change builtin", "keep"]);

    let failed = laptop_with_nvidia("card-failed", "nouveau");
    failed.package("nvidia-open", BOOTED_AT - 60);
    failed.trial(1);
    let (text, _, actions) = failed.card();
    assert!(text.contains("didn't start"));
    assert_eq!(actions, ["change builtin"]);
}

#[test]
fn a_kept_driver_says_its_version_and_whether_the_card_sleeps() {
    let machine = laptop_with_nvidia("card-kept", "nvidia");
    machine.package("nvidia-open", BOOTED_AT - 60);
    machine.loaded("nvidia");
    machine.sleeps(LAPTOP_NVIDIA, "suspended");
    let (text, note, actions) = machine.card();
    assert_eq!(text, "Uses NVIDIA's driver, version 620.73.04.");
    assert!(note.starts_with("Asleep right now"));
    assert_eq!(actions, ["change builtin"]);
    let facts = machine.facts();
    let sleeper = facts
        .graphics
        .sleeper(&Places::under(machine.root.clone()), &facts.machine)
        .unwrap();
    assert!(!sleeper.has_changed());
    machine.sleeps(LAPTOP_NVIDIA, "active");
    assert!(sleeper.has_changed());
    assert!(machine.card().1.starts_with("Awake right now"));
}

#[test]
fn a_removed_driver_still_loaded_asks_for_the_restart_only() {
    let machine = laptop_with_nvidia("card-removed", "nvidia");
    machine.loaded("nvidia");
    assert_eq!(machine.card().2, ["restart"]);
}

#[test]
fn a_driver_that_is_off_says_why_and_can_be_tried_again_unless_it_has_no_module() {
    for (why, words, again) in [
        ("unkept", "wasn't kept", true),
        ("session_failed", "couldn't start", true),
        ("by_hand", "turned off", true),
        ("no_module", "isn't ready for Linux 7.3.7-arch1-1", false),
    ] {
        let machine = laptop_with_nvidia(&format!("card-off-{why}"), "nouveau");
        machine.package("nvidia-open", BOOTED_AT - 60);
        machine.off(why);
        let (text, _, actions) = machine.card();
        assert!(text.contains(words), "{text}");
        assert_eq!(actions.contains(&"again".to_string()), again, "{why}");
        assert_eq!(can_be_tried_again(&machine.facts().trial).is_ok(), again);
    }
    let nothing_off = laptop_with_nvidia("card-off-none", "nouveau");
    let refused = can_be_tried_again(&nothing_off.facts().trial).unwrap_err();
    assert_eq!(refused.code, "not_found");
}

#[test]
fn a_driver_turned_off_while_it_still_runs_asks_for_the_restart() {
    let machine = laptop_with_nvidia("card-off-runs", "nvidia");
    machine.package("nvidia-open", BOOTED_AT - 60);
    machine.off("by_hand");
    assert_eq!(machine.card().2, ["change builtin", "restart"]);
}

#[test]
fn a_locked_down_computer_says_why_and_offers_nothing() {
    let machine = laptop_with_nvidia("card-locked", "nouveau");
    machine.file("sys/module/module/parameters/sig_enforce", "Y\n");
    let (text, _, actions) = machine.card();
    assert!(text.contains("only starts signed drivers"));
    assert!(actions.is_empty());
}

#[test]
fn a_wifi_card_without_internet_says_how_to_get_online() {
    let machine = Machine::new("card-wl");
    machine.pci("0000:02:00.0", WIRELESS, ("14e4", "4365"), None);
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    let read = |online| {
        page::page(&Facts::read(
            &Places::under(machine.root.clone()),
            online,
            HashSet::new(),
            Kept::default(),
        ))
    };
    let id = "pci:0000:02:00.0";
    let offline = read(false);
    assert!(words(device(&offline, id)).contains("needs the internet"));
    let note = &device(&offline, id)["card"]["note"];
    assert!(note.as_str().unwrap().contains("USB tethering"));
    let online = read(true);
    assert_eq!(device(&online, id)["card"]["note"], Value::Null);

    machine.package("broadcom-wl", BOOTED_AT + 60);
    let topic = read(true);
    let actions = &device(&topic, id)["card"]["actions"];
    assert_eq!(actions[1]["do"], json!("restart"));
}

#[test]
fn microcode_updated_since_the_start_is_a_plain_row_that_says_when_it_loads() {
    let machine = Machine::new("card-microcode");
    let offered = machine.page();
    assert_eq!(
        device(&offered, "cpu")["card"]["actions"][0]["choice"],
        json!("microcode")
    );
    machine.package("intel-ucode", BOOTED_AT + 60);
    let waiting = machine.page();
    let processor = device(&waiting, "cpu");
    assert_eq!(processor["card"], Value::Null);
    assert_eq!(
        processor["about"],
        json!("Processor, newer fixes load at the next restart")
    );
}

#[test]
fn a_card_left_with_no_driver_is_not_said_to_run_on_the_built_in_one() {
    let machine = Machine::new("card-bare");
    machine.pci(LAPTOP_NVIDIA, DISPLAY_3D, ("10de", "25a2"), None);
    machine.kernel("7.3.6-arch1-1", "linux");
    machine.running("7.3.6-arch1-1", "");
    machine.package("nvidia-open", BOOTED_AT - 60);
    let (text, _, actions) = machine.card();
    assert!(text.contains("has no driver"), "{text}");
    assert_eq!(actions, ["change builtin"]);
    machine.trial(1);
    let (text, _, actions) = machine.card();
    assert!(text.contains("no driver right now"), "{text}");
    assert_eq!(actions, ["change builtin", "restart"]);
}

#[test]
fn a_driver_mars_did_not_install_is_left_alone() {
    for (name, card) in [("card-foreign", "25a2"), ("card-foreign-old", "1c8d")] {
        let machine = Machine::new(name);
        machine.pci(LAPTOP_NVIDIA, DISPLAY_3D, ("10de", card), Some("nvidia"));
        machine.kernel("7.3.6-arch1-1", "linux");
        machine.running("7.3.6-arch1-1", "");
        machine.loaded("nvidia");
        machine.file(
            "usr/lib/modules/7.3.6-arch1-1/modules.dep",
            "updates/dkms/nvidia-drm.ko.zst: updates/dkms/nvidia.ko.zst\nupdates/dkms/nvidia.ko.zst:\n",
        );
        let (text, _, actions) = machine.card();
        assert!(text.contains("Mars didn't install"), "{text}");
        assert!(actions.is_empty());
        assert_eq!(device(&machine.page(), &nvidia_id())["choices"], json!([]));
    }
}

#[test]
fn a_second_linux_without_the_driver_can_get_it_too() {
    let machine = laptop_with_nvidia("card-second-kernel", "nouveau");
    machine.package("nvidia-open", BOOTED_AT - 60);
    machine.kernel("6.12.9-1-lts", "linux-lts");
    machine.off("no_module");
    let (text, _, actions) = machine.card();
    assert!(text.contains("isn't installed for Linux"), "{text}");
    assert_eq!(actions, ["change builtin", "change rest"]);
    assert_eq!(machine.install(&nvidia_id(), "rest"), ["nvidia-open-lts"]);

    let built_here = laptop_with_nvidia("card-second-headers", "nouveau");
    built_here.package("nvidia-open-dkms", BOOTED_AT - 60);
    built_here.package("linux-headers", BOOTED_AT - 60);
    built_here.kernel("7.3.6-zen1-1-zen", "linux-zen");
    built_here.off("no_module");
    let rest = built_here.install(&nvidia_id(), "rest");
    assert_eq!(rest, ["linux-zen-headers"]);

    let other_package = laptop_with_nvidia("card-second-dkms", "nouveau");
    other_package.package("nvidia-open", BOOTED_AT - 60);
    other_package.kernel("7.3.6-zen1-1-zen", "linux-zen");
    other_package.off("no_module");
    let (_, note, actions) = other_package.card();
    assert!(note.contains("remove NVIDIA's driver, then install it again"));
    assert_eq!(actions, ["change builtin"]);
}

#[test]
fn a_driver_from_elsewhere_without_a_module_says_what_drives_the_card() {
    for (bound_to, now, actions) in [
        (Some("nvidia"), "From the next restart", vec!["restart"]),
        (None, "no driver right now", vec!["restart"]),
        (Some("nouveau"), "uses the built-in one", vec![]),
    ] {
        let machine = Machine::new("card-elsewhere-not-ready");
        machine.pci(LAPTOP_NVIDIA, DISPLAY, ("10de", "1c8d"), bound_to);
        machine.kernel("7.3.7-arch1-1", "linux");
        machine.running("7.3.7-arch1-1", "");
        machine.nvidia_580_from_the_aur();
        machine.off("no_module");
        let (text, note, shown) = machine.card();
        assert!(
            text.contains("isn't ready for Linux 7.3.7-arch1-1"),
            "{text}"
        );
        assert!(text.contains(now), "{text}");
        assert!(note.contains("turns it back on"));
        assert_eq!(shown, actions);
        assert_eq!(device(&machine.page(), &nvidia_id())["choices"], json!([]));
    }
}

#[test]
fn a_driver_from_elsewhere_turned_off_says_so_and_offers_no_other() {
    let machine = laptop_with_nvidia("card-elsewhere-off", "nouveau");
    machine.nvidia_580_from_the_aur();
    machine.off("by_hand");
    let (text, note, actions) = machine.card();
    assert!(
        text.contains("is turned off. This card uses the built-in one."),
        "{text}"
    );
    assert!(note.contains("mars-drivers on"));
    assert!(actions.is_empty());
    assert_eq!(device(&machine.page(), &nvidia_id())["choices"], json!([]));
}

#[test]
fn a_driver_from_elsewhere_the_card_does_not_use_yet_asks_for_a_restart() {
    let machine = laptop_with_nvidia("card-elsewhere-new", "nouveau");
    machine.nvidia_580_from_the_aur();
    let (text, _, actions) = machine.card();
    assert!(text.contains("isn't using it"), "{text}");
    assert_eq!(actions, ["restart"]);
    assert_eq!(device(&machine.page(), &nvidia_id())["choices"], json!([]));
}

#[test]
fn a_driver_from_nvidias_installer_is_known_before_it_first_loads() {
    let machine = laptop_with_nvidia("card-installer-new", "nouveau");
    machine.file(
        "usr/lib/modules/7.3.6-arch1-1/modules.dep",
        "kernel/drivers/video/nvidia.ko.zst:\n",
    );
    let (text, _, actions) = machine.card();
    assert!(text.contains("isn't using it"), "{text}");
    assert_eq!(actions, ["restart"]);
    assert_eq!(device(&machine.page(), &nvidia_id())["choices"], json!([]));
}

#[test]
fn a_driver_from_elsewhere_is_known_after_an_update_took_the_running_linux_away() {
    let machine = laptop_with_nvidia("card-elsewhere-updated", "nvidia");
    machine.nvidia_580_from_the_aur();
    machine.loaded("nvidia");
    let (text, _, actions) = machine.card();
    assert!(
        text.contains("Uses an NVIDIA driver that Mars didn't install"),
        "{text}"
    );
    assert!(actions.is_empty());
}
