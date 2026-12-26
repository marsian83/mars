#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::Read as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use common::power::{after_power_caught_up, copy_recorded_laptop};
use common::wayland::{Compositor, FIRST_BOUND, word};
use common::{Core, eventually, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};

const PROFILE: &str = "sys/firmware/acpi/platform_profile";

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = env::temp_dir().join(format!("mars-core-power-{}-{name}", process::id()));
        common::remove_dir_if_present(&dir);
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.0);
    }
}

fn world(name: &str) -> (Scratch, PathBuf, PathBuf) {
    let scratch = Scratch::new(name);
    let (root, state) = (scratch.0.join("root"), scratch.0.join("state"));
    copy_recorded_laptop(&root, &state);
    (scratch, root, state)
}

fn start(root: &Path, state: &Path, extra: &[&str]) -> Core {
    let mut args = vec!["--modules", "power"];
    args.extend_from_slice(extra);
    Core::start_with(
        &args,
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("MARS_POWER_STATE_DIR", state.to_str().unwrap()),
        ],
    )
}

fn assert_recorded_topics(core: &Core) {
    after_power_caught_up(core);
    let b = snap(&core.socket(), "power.battery");
    assert_eq!(b["battery"], 79);
    assert_eq!(b["ac"], true);
    assert_eq!(b["status"], "Charging");
    assert_eq!(b["charging"], true);
    assert_eq!(b["low"], false);
    assert_eq!(b["class"], "charging");
    assert_eq!(b["mode"], "Performance");
    assert_eq!(b["footer"], "Health 82% · 562 cycles");
    let m = snap(&core.socket(), "power.mode");
    assert_eq!(m["current"], "performance");
    assert_eq!(m["note"], "Performance while plugged in");
    assert_eq!(m["profiles"].as_array().unwrap().len(), 4);
    let l = snap(&core.socket(), "power.limit");
    assert_eq!(
        (l["limit"].as_i64(), l["hint"].as_str()),
        (Some(80), Some("Holds at 80% while plugged in"))
    );
    let fw = snap(&core.socket(), "power.firmware");
    assert_eq!(fw.as_array().unwrap().len(), 2);
}

#[test]
fn the_recorded_battery_and_mode() {
    let (_scratch, root, state) = world("read");
    let core = start(&root, &state, &[]);
    assert_recorded_topics(&core);
    fs::write(root.join(PROFILE), "quiet\n").unwrap();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.mode")["current"] == "quiet"
    });
    let mut c = core.client(Role::Ctl);
    let tip = c.call("power.cpu_now", json!({})).unwrap().unwrap();
    assert!(tip["text"].as_str().unwrap().starts_with("Load "), "{tip}");
}

const LIMIT_FILE: &str = "sys/class/power_supply/BAT1/charge_control_end_threshold";
const USB_CHARGING: &str =
    "sys/class/firmware-attributes/samsung-galaxybook/attributes/usb_charging/current_value";
const ADAPTER_ONLINE: &str = "sys/class/power_supply/ADP1/online";
const CPUS: &str = "sys/devices/system/cpu";
const CPUS_ENERGY_PREFERENCE: &str =
    "sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference";
const KEPT_MODE: &str = "power-mode";
const NO_ACCESS: &str = "No write access: run setup.sh to set up power control.";

fn energy_preference(root: &Path, cpu: &str) -> PathBuf {
    root.join(CPUS)
        .join(cpu)
        .join("cpufreq/energy_performance_preference")
}

fn with_energy_preferences(root: &Path) {
    for cpu in ["cpu0", "cpu1", "cpufreq"] {
        let path = energy_preference(root, cpu);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "balance_performance\n").unwrap();
    }
}

fn saved_state(state: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(state.join("power.json")).unwrap()).unwrap()
}

fn file(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative)).unwrap()
}

fn picks_a_mode_and_remembers_it_for_its_power_source(c: &mut Client, root: &Path, state: &Path) {
    assert_eq!(
        c.call("power.mode", json!({"name": "low-power"})).unwrap(),
        Ok(json!({}))
    );
    assert_eq!(file(root, PROFILE), "low-power");
    for cpu in ["cpu0", "cpu1"] {
        assert_eq!(
            fs::read_to_string(energy_preference(root, cpu)).unwrap(),
            "power"
        );
    }
    assert_eq!(
        fs::read_to_string(energy_preference(root, "cpufreq")).unwrap(),
        "balance_performance\n",
        "only cpuN folders"
    );
    assert_eq!(
        saved_state(state)["profile"],
        "quiet",
        "the battery's mode stays"
    );
    assert_eq!(saved_state(state)["charger_profile"], "low-power");
    fs::write(root.join(ADAPTER_ONLINE), "0\n").unwrap();
    eventually(NEXT_DAEMON_TICK, || file(root, PROFILE).trim() == "quiet");
    c.call("power.mode", json!({"name": "balanced"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        saved_state(state)["profile"],
        "balanced",
        "on battery: remembered"
    );
    assert_eq!(saved_state(state)["charger_profile"], "low-power");
    assert_eq!(
        fs::read_to_string(energy_preference(root, "cpu0")).unwrap(),
        "balance_power",
        "on battery: balanced rests lower"
    );
    fs::write(root.join(ADAPTER_ONLINE), "1\n").unwrap();
}

fn sets_the_limit_and_one_full_charge(c: &mut Client, core: &Core, root: &Path, state: &Path) {
    assert_eq!(
        c.call("power.limit", json!({"value": 85})).unwrap(),
        Ok(json!({}))
    );
    assert_eq!(file(root, LIMIT_FILE), "85");
    assert_eq!(saved_state(state)["charge_limit"], 85);
    assert_eq!(snap(&core.socket(), "power.limit")["limit"], 85);
    c.call("power.full_once", json!({"on": true}))
        .unwrap()
        .unwrap();
    assert_eq!(file(root, LIMIT_FILE), "100");
    let saved = saved_state(state);
    assert_eq!(
        (saved["charge_limit"].clone(), saved["full_once"].clone()),
        (json!(85), json!(true))
    );
    assert_eq!(snap(&core.socket(), "power.limit")["once"], true);
    c.call("power.limit", json!({"value": 90}))
        .unwrap()
        .unwrap();
    assert!(
        saved_state(state).get("full_once").is_none(),
        "a new limit ends 100% once"
    );
    c.call("power.full_once", json!({"on": true}))
        .unwrap()
        .unwrap();
    c.call("power.full_once", json!({"on": false}))
        .unwrap()
        .unwrap();
    assert_eq!(file(root, LIMIT_FILE), "90");
    assert!(saved_state(state).get("full_once").is_none());
}

#[test]
fn panel_writes_reach_the_tree_and_the_state_file() {
    let (_scratch, root, state) = world("writes");
    with_energy_preferences(&root);
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let mut c = core.client(Role::Ctl);
    picks_a_mode_and_remembers_it_for_its_power_source(&mut c, &root, &state);
    sets_the_limit_and_one_full_charge(&mut c, &core, &root, &state);
    assert_eq!(
        c.call("power.firmware", json!({"id": "usb_charging", "on": true}))
            .unwrap(),
        Ok(json!({}))
    );
    assert_eq!(file(&root, USB_CHARGING), "1");
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.firmware")[0]["on"] == true
    });
    assert_eq!(
        refusal(&mut c, "power.mode", json!({"name": "turbo"})),
        "bad_request"
    );
    assert_eq!(
        refusal(&mut c, "power.limit", json!({"value": 83})),
        "bad_request",
        "steps of 5"
    );
    fs::set_permissions(root.join(PROFILE), fs::Permissions::from_mode(0o444)).unwrap();
    let refused = c
        .call("power.mode", json!({"name": "quiet"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused.code.as_str(), refused.msg.as_str()),
        ("failed", NO_ACCESS)
    );
}

const SEAT: u32 = FIRST_BOUND;
const IDLE_NOTIFIER: u32 = SEAT + 1;
const IDLE_NOTIFICATION: u32 = SEAT + 2;
const GET_INPUT_IDLE_NOTIFICATION: u16 = 2;
const IDLED: u16 = 0;
const RESUMED: u16 = 1;
const IDLE_GLOBALS: [(u32, &str, u32); 2] = [(3, "ext_idle_notifier_v1", 2), (9, "wl_seat", 9)];

#[test]
fn the_cpus_go_fast_while_the_compositor_sees_input() {
    let (scratch, root, state) = world("boost");
    with_energy_preferences(&root);
    let display = scratch.0.join("wayland-test");
    let compositor = Compositor::serve(&display, &IDLE_GLOBALS, 3);
    let core = Core::start_with(
        &["--modules", "power"],
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("MARS_POWER_STATE_DIR", state.to_str().unwrap()),
            ("WAYLAND_DISPLAY", display.to_str().unwrap()),
        ],
    );
    let asked = compositor
        .asked
        .recv_timeout(Duration::from_secs(5))
        .expect("core asked for the idle signal");
    let asked = asked.last().unwrap();
    assert_eq!(
        (asked.object, asked.opcode),
        (IDLE_NOTIFIER, GET_INPUT_IDLE_NOTIFICATION)
    );
    assert_eq!(
        [0, 4, 8].map(|at| word(&asked.args, at)),
        [IDLE_NOTIFICATION, 1500, SEAT]
    );
    let mut c = core.client(Role::Ctl);
    c.call("power.mode", json!({"name": "low-power"}))
        .unwrap()
        .unwrap();
    let preference_is = |wanted: &str| {
        eventually(Duration::from_secs(3), || {
            fs::read_to_string(energy_preference(&root, "cpu0"))
                .unwrap()
                .trim()
                == wanted
        });
    };
    compositor.send(IDLE_NOTIFICATION, IDLED);
    preference_is("power");
    compositor.send(IDLE_NOTIFICATION, RESUMED);
    preference_is("performance");
    compositor.send(IDLE_NOTIFICATION, IDLED);
    preference_is("power");
    compositor.send(IDLE_NOTIFICATION, RESUMED);
    preference_is("performance");
    compositor.stop();
    preference_is("power");
}

fn world_with_cpu_modes_only(name: &str) -> (Scratch, PathBuf, PathBuf) {
    let (scratch, root, state) = world(name);
    fs::remove_file(root.join(PROFILE)).unwrap();
    with_energy_preferences(&root);
    for cpu in ["cpu0", "cpu1"] {
        fs::write(
            energy_preference(&root, cpu)
                .with_file_name("energy_performance_available_preferences"),
            "default performance balance_performance balance_power \n",
        )
        .unwrap();
    }
    (scratch, root, state)
}

#[test]
fn without_firmware_modes_the_cpus_preferences_are_the_modes() {
    let (_scratch, root, state) = world_with_cpu_modes_only("cpu-modes");
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let offered = snap(&core.socket(), "power.mode");
    let ids: Vec<&str> = offered["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|profile| profile["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["balanced", "performance"], "quiet is a firmware mode");
    assert_eq!(offered["writable"], true);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.mode")["current"] == "performance"
            && file(&root, CPUS_ENERGY_PREFERENCE) == "performance"
    });
    let mut c = core.client(Role::Ctl);
    assert_eq!(
        c.call("power.mode", json!({"name": "balanced"})).unwrap(),
        Ok(json!({}))
    );
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.mode")["current"] == "balanced"
            && file(&root, CPUS_ENERGY_PREFERENCE) == "balance_performance"
    });
    assert_eq!(file(&core.dir, KEPT_MODE), "balanced");
    assert_eq!(
        saved_state(&state)["profile"],
        "quiet",
        "the battery's mode stays"
    );
    assert_eq!(saved_state(&state)["charger_profile"], "balanced");
    assert_eq!(
        refusal(&mut c, "power.mode", json!({"name": "low-power"})),
        "failed",
        "these CPUs take no preference that low-power rests at"
    );
    assert_eq!(file(&core.dir, KEPT_MODE), "balanced");
}

#[test]
fn a_cpu_mode_picked_outside_the_panel_pops_up() {
    let (_scratch, root, state) = world_with_cpu_modes_only("cpu-modes-osd");
    let core = Core::start_with(
        &["--modules", "power,osd"],
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("MARS_POWER_STATE_DIR", state.to_str().unwrap()),
        ],
    );
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.mode")["current"] == "performance"
    });
    let mut ui = core.client(Role::Ui);
    ui.sub(&["osd"]).unwrap().unwrap();
    let mut c = core.client(Role::Ctl);
    c.call("power.mode", json!({"name": "balanced"}))
        .unwrap()
        .unwrap();
    let popup = common::until(&mut ui, Duration::from_secs(3), |m| {
        matches!(m, mars_core_proto::FromCore::Ev { .. })
    });
    let mars_core_proto::FromCore::Ev { data, .. } = popup else {
        unreachable!()
    };
    assert_eq!(data.into_owned()["text"], "Balanced");
}

#[test]
fn on_battery_a_cpu_mode_is_the_remembered_one_and_a_pick_is_remembered() {
    let (_scratch, root, state) = world_with_cpu_modes_only("cpu-modes-battery");
    fs::write(root.join(ADAPTER_ONLINE), "0\n").unwrap();
    for cpu in ["cpu0", "cpu1"] {
        fs::write(
            energy_preference(&root, cpu)
                .with_file_name("energy_performance_available_preferences"),
            "default performance balance_performance balance_power power \n",
        )
        .unwrap();
    }
    fs::write(state.join("power.json"), r#"{"profile": "low-power"}"#).unwrap();
    let core = start(&root, &state, &[]);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.mode")["current"] == "low-power"
            && file(&root, CPUS_ENERGY_PREFERENCE) == "power"
    });
    let mut c = core.client(Role::Ctl);
    c.call("power.mode", json!({"name": "balanced"}))
        .unwrap()
        .unwrap();
    assert_eq!(file(&core.dir, KEPT_MODE), "balanced");
    assert_eq!(file(&root, CPUS_ENERGY_PREFERENCE), "balance_power");
    assert_eq!(saved_state(&state)["profile"], "balanced");
}

#[test]
fn a_remembered_mode_this_machine_lacks_gives_way_to_balanced() {
    let (_scratch, root, state) = world_with_cpu_modes_only("cpu-modes-lacking");
    fs::write(root.join(ADAPTER_ONLINE), "0\n").unwrap();
    assert_eq!(saved_state(&state)["profile"], "quiet");
    let core = start(&root, &state, &[]);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.mode")["current"] == "balanced"
            && file(&root, CPUS_ENERGY_PREFERENCE) == "balance_power"
    });
    assert_eq!(saved_state(&state)["profile"], "quiet");
}

#[test]
fn a_cpu_mode_the_cpus_refuse_is_not_recorded() {
    let (_scratch, root, state) = world_with_cpu_modes_only("cpu-modes-refused");
    for cpu in ["cpu0", "cpu1"] {
        fs::set_permissions(
            energy_preference(&root, cpu),
            fs::Permissions::from_mode(0o444),
        )
        .unwrap();
    }
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    assert_eq!(snap(&core.socket(), "power.mode")["writable"], false);
    let mut c = core.client(Role::Ctl);
    let refused = c
        .call("power.mode", json!({"name": "performance"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused.code.as_str(), refused.msg.as_str()),
        ("failed", NO_ACCESS)
    );
    assert!(!core.dir.join(KEPT_MODE).exists());
    assert_eq!(file(&root, CPUS_ENERGY_PREFERENCE), "balance_performance\n");
}

#[test]
fn without_firmware_modes_or_cpu_preferences_there_are_no_modes() {
    let (_scratch, root, state) = world("no-modes");
    fs::remove_file(root.join(PROFILE)).unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let offered = snap(&core.socket(), "power.mode");
    assert_eq!(offered["profiles"], json!([]));
    assert_eq!(offered["writable"], false);
    let mut c = core.client(Role::Ctl);
    assert_eq!(
        refusal(&mut c, "power.mode", json!({"name": "quiet"})),
        "failed"
    );
    assert!(!core.dir.join(KEPT_MODE).exists());
}

const CHARGE_TYPES: &str = "sys/class/power_supply/BAT1/charge_types";
const MAKERS_LIMIT: &str = "long_life_charging";

fn makers_limit_switch(core: &Core) -> Option<Value> {
    snap(&core.socket(), "power.firmware")
        .as_array()
        .unwrap()
        .iter()
        .find(|switch| switch["id"] == MAKERS_LIMIT)
        .cloned()
}

#[test]
fn a_battery_with_only_its_makers_limit_gets_a_switch_for_it() {
    let (_scratch, root, state) = world("makers-limit");
    fs::remove_file(root.join(LIMIT_FILE)).unwrap();
    fs::write(root.join(CHARGE_TYPES), "Fast [Standard] Long_Life\n").unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    assert_eq!(makers_limit_switch(&core).unwrap()["on"], false);
    assert_eq!(snap(&core.socket(), "power.limit")["supported"], false);
    let mut c = core.client(Role::Ctl);
    assert_eq!(
        c.call("power.firmware", json!({"id": MAKERS_LIMIT, "on": true}))
            .unwrap(),
        Ok(json!({}))
    );
    assert_eq!(file(&root, CHARGE_TYPES), "Long_Life");
}

#[test]
fn the_makers_limit_is_on_while_long_life_is_the_active_charge_type() {
    let (_scratch, root, state) = world("makers-limit-on");
    fs::remove_file(root.join(LIMIT_FILE)).unwrap();
    fs::write(root.join(CHARGE_TYPES), "Standard [Long_Life]\n").unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    assert_eq!(makers_limit_switch(&core).unwrap()["on"], true);
    let mut c = core.client(Role::Ctl);
    assert_eq!(
        c.call("power.firmware", json!({"id": MAKERS_LIMIT, "on": false}))
            .unwrap(),
        Ok(json!({}))
    );
    assert_eq!(file(&root, CHARGE_TYPES), "Standard");
}

#[test]
fn turning_the_makers_limit_off_leaves_another_charge_type_alone() {
    let (_scratch, root, state) = world("makers-limit-fast");
    fs::remove_file(root.join(LIMIT_FILE)).unwrap();
    fs::write(root.join(CHARGE_TYPES), "[Fast] Standard Long_Life\n").unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    assert_eq!(makers_limit_switch(&core).unwrap()["on"], false);
    let mut c = core.client(Role::Ctl);
    assert_eq!(
        c.call("power.firmware", json!({"id": MAKERS_LIMIT, "on": false}))
            .unwrap(),
        Ok(json!({}))
    );
    assert_eq!(file(&root, CHARGE_TYPES), "[Fast] Standard Long_Life\n");
}

#[test]
fn no_makers_limit_switch_beside_a_level_or_without_long_life() {
    let (_scratch, root, state) = world("makers-limit-level");
    fs::write(root.join(CHARGE_TYPES), "[Standard] Long_Life\n").unwrap();
    let beside_a_level = start(&root, &state, &[]);
    after_power_caught_up(&beside_a_level);
    assert_eq!(makers_limit_switch(&beside_a_level), None);
    assert_eq!(
        snap(&beside_a_level.socket(), "power.limit")["supported"],
        true
    );
    let mut c = beside_a_level.client(Role::Ctl);
    assert_eq!(
        refusal(
            &mut c,
            "power.firmware",
            json!({"id": MAKERS_LIMIT, "on": true})
        ),
        "failed"
    );
    assert_eq!(file(&root, CHARGE_TYPES), "[Standard] Long_Life\n");
    drop(c);
    drop(beside_a_level);
    fs::remove_file(root.join(LIMIT_FILE)).unwrap();
    fs::write(
        root.join(CHARGE_TYPES),
        "Trickle Fast [Standard] Adaptive\n",
    )
    .unwrap();
    let without_long_life = start(&root, &state, &[]);
    after_power_caught_up(&without_long_life);
    assert_eq!(makers_limit_switch(&without_long_life), None);
    let mut c = without_long_life.client(Role::Ctl);
    assert_eq!(
        refusal(
            &mut c,
            "power.firmware",
            json!({"id": MAKERS_LIMIT, "on": true})
        ),
        "failed"
    );
    assert_eq!(
        file(&root, CHARGE_TYPES),
        "Trickle Fast [Standard] Adaptive\n"
    );
}

const START_FILE: &str = "sys/class/power_supply/BAT1/charge_control_start_threshold";

fn picks_the_limit(client: &mut Client, value: i64) {
    assert_eq!(
        client.call("power.limit", json!({"value": value})).unwrap(),
        Ok(json!({}))
    );
}

#[test]
fn a_start_level_the_laptop_has_set_follows_the_limit() {
    let (_scratch, root, state) = world("start-level");
    fs::write(root.join(START_FILE), "75\n").unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let mut c = core.client(Role::Ctl);
    picks_the_limit(&mut c, 60);
    assert_eq!(
        (file(&root, START_FILE), file(&root, LIMIT_FILE)),
        ("50".into(), "60".into())
    );
    picks_the_limit(&mut c, 90);
    assert_eq!(
        (file(&root, START_FILE), file(&root, LIMIT_FILE)),
        ("80".into(), "90".into())
    );
    c.call("power.full_once", json!({"on": true}))
        .unwrap()
        .unwrap();
    assert_eq!(
        (file(&root, START_FILE), file(&root, LIMIT_FILE)),
        ("99".into(), "100".into()),
        "nothing under full holds the charge back"
    );
}

#[test]
fn a_start_level_moves_down_before_the_limit_and_up_after_it() {
    let (_scratch, root, state) = world("start-level-order");
    fs::write(root.join(START_FILE), "75\n").unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    fs::set_permissions(root.join(LIMIT_FILE), fs::Permissions::from_mode(0o444)).unwrap();
    let mut c = core.client(Role::Ctl);
    assert_eq!(
        refusal(&mut c, "power.limit", json!({"value": 60})),
        "failed"
    );
    assert_eq!(file(&root, START_FILE), "50", "down before the limit");
    assert_eq!(
        refusal(&mut c, "power.limit", json!({"value": 90})),
        "failed"
    );
    assert_eq!(file(&root, START_FILE), "50", "up only after the limit");
}

#[test]
fn a_start_level_that_wont_move_doesnt_fail_the_limit() {
    let (_scratch, root, state) = world("start-level-stuck");
    fs::write(root.join(START_FILE), "75\n").unwrap();
    fs::set_permissions(root.join(START_FILE), fs::Permissions::from_mode(0o444)).unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let mut c = core.client(Role::Ctl);
    picks_the_limit(&mut c, 60);
    assert_eq!(
        (file(&root, START_FILE), file(&root, LIMIT_FILE)),
        ("75\n".into(), "60".into())
    );
}

#[test]
fn the_saved_limit_is_put_back_under_custom_charging_at_start() {
    let (_scratch, root, state) = world("custom-charging-kept");
    fs::write(root.join(CHARGE_TYPES), "Standard [Adaptive] Custom\n").unwrap();
    let _core = start(&root, &state, &[]);
    eventually(Duration::from_secs(3), || {
        file(&root, CHARGE_TYPES) == "Custom"
    });
    assert_eq!(file(&root, LIMIT_FILE), "80");
}

#[test]
fn a_start_level_the_laptop_never_set_is_left_alone() {
    let (_scratch, root, state) = world("start-level-unset");
    fs::write(root.join(START_FILE), "0\n").unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let mut c = core.client(Role::Ctl);
    picks_the_limit(&mut c, 60);
    assert_eq!(
        (file(&root, START_FILE), file(&root, LIMIT_FILE)),
        ("0\n".into(), "60".into())
    );
}

#[test]
fn a_limit_only_holds_under_custom_charging_where_the_battery_has_it() {
    let (_scratch, root, state) = world("custom-charging");
    fs::write(state.join("power.json"), "{}").unwrap();
    fs::write(
        root.join(CHARGE_TYPES),
        "Trickle Fast Standard [Adaptive] Custom\n",
    )
    .unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    assert_eq!(file(&root, LIMIT_FILE), "80\n");
    assert_eq!(snap(&core.socket(), "power.limit")["limit"], 100);
    let mut c = core.client(Role::Ctl);
    picks_the_limit(&mut c, 85);
    assert_eq!(
        (file(&root, LIMIT_FILE), file(&root, CHARGE_TYPES)),
        ("85".into(), "Custom".into())
    );
}

#[test]
fn charging_to_full_leaves_custom_charging_for_standard() {
    let (_scratch, root, state) = world("custom-charging-full");
    fs::write(root.join(CHARGE_TYPES), "Standard Adaptive [Custom]\n").unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let mut c = core.client(Role::Ctl);
    picks_the_limit(&mut c, 100);
    assert_eq!(file(&root, CHARGE_TYPES), "Standard");
    fs::write(root.join(CHARGE_TYPES), "Standard [Adaptive] Custom\n").unwrap();
    picks_the_limit(&mut c, 100);
    assert_eq!(
        file(&root, CHARGE_TYPES),
        "Standard [Adaptive] Custom\n",
        "only Custom is left for Standard"
    );
}

#[test]
fn the_daemon_half_keeps_the_battery_mode_and_the_history() {
    let (_scratch, root, state) = world("daemon");
    with_energy_preferences(&root);
    fs::write(root.join(ADAPTER_ONLINE), "0\n").unwrap();
    let _core = start(&root, &state, &[]);
    eventually(Duration::from_secs(3), || {
        file(&root, PROFILE).trim() == "quiet"
    });
    eventually(Duration::from_secs(3), || {
        file(&root, CPUS_ENERGY_PREFERENCE).trim() == "balance_power"
    });
    eventually(Duration::from_secs(3), || {
        fs::read_to_string(state.join("power-history.jsonl"))
            .is_ok_and(|history| history.contains(r#""ac":0"#))
    });
}

const NEXT_DAEMON_TICK: Duration = Duration::from_secs(40);

#[test]
fn balanced_rests_the_cpus_lower_once_the_charger_is_pulled() {
    let (_scratch, root, state) = world("unplugged-balanced");
    with_energy_preferences(&root);
    fs::write(state.join("power.json"), r#"{"profile": "balanced"}"#).unwrap();
    let core = start(&root, &state, &[]);
    after_power_caught_up(&core);
    let mut c = core.client(Role::Ctl);
    c.call("power.mode", json!({"name": "balanced"}))
        .unwrap()
        .unwrap();
    assert_eq!(file(&root, CPUS_ENERGY_PREFERENCE), "balance_performance");
    fs::write(root.join(ADAPTER_ONLINE), "0\n").unwrap();
    eventually(NEXT_DAEMON_TICK, || {
        file(&root, CPUS_ENERGY_PREFERENCE) == "balance_power"
    });
    assert_eq!(file(&root, PROFILE), "balanced");
}

#[test]
fn a_mode_changed_elsewhere_pops_up_unless_the_panel_shows() {
    let (_scratch, root, state) = world("osd");
    fs::write(root.join(PROFILE), "quiet\n").unwrap();
    let core = Core::start_with(
        &["--modules", "power,osd"],
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("MARS_POWER_STATE_DIR", state.to_str().unwrap()),
        ],
    );
    after_power_caught_up(&core);
    let mut ui = core.client(Role::Ui);
    ui.sub(&["osd"]).unwrap().unwrap();
    ui.call("power.details_open", json!({"on": false}))
        .unwrap()
        .unwrap();
    fs::write(root.join(PROFILE), "balanced\n").unwrap();
    let popup = common::until(&mut ui, Duration::from_secs(3), |m| {
        matches!(m, mars_core_proto::FromCore::Ev { .. })
    });
    let mars_core_proto::FromCore::Ev { data, .. } = popup else {
        unreachable!()
    };
    assert_eq!(
        data.into_owned(),
        json!({"kind": "message", "icon": "power-profile-balanced-symbolic", "text": "Balanced"})
    );
    ui.call("ui.shown", json!({"surfaces": ["power"]}))
        .unwrap()
        .unwrap();
    fs::write(root.join(PROFILE), "quiet\n").unwrap();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.mode")["current"] == "quiet"
    });
    let until = Instant::now() + Duration::from_millis(500);
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let heard = ui.recv_timeout(left).unwrap();
        assert!(
            !matches!(heard, Some(mars_core_proto::FromCore::Ev { .. })),
            "{heard:?}"
        );
    }
}

#[test]
fn observe_mode_denies_every_write() {
    let (_scratch, root, state) = world("observe");
    fs::set_permissions(root.join(PROFILE), fs::Permissions::from_mode(0o444)).unwrap();
    let core = start(&root, &state, &["--observe"]);
    after_power_caught_up(&core);
    let m = snap(&core.socket(), "power.mode");
    assert_eq!(
        (m["writable"].as_bool(), m["error"].as_str()),
        (Some(false), Some(NO_ACCESS))
    );
    let mut c = core.client(Role::Ctl);
    for (verb, args) in [
        ("power.mode", json!({"name": "quiet"})),
        ("power.limit", json!({"value": 85})),
        ("power.full_once", json!({"on": true})),
        ("power.firmware", json!({"id": "usb_charging", "on": true})),
        ("power.awake", json!({"on": true, "for_s": 3600})),
    ] {
        assert_eq!(refusal(&mut c, verb, args), "denied", "{verb}");
    }
    assert_eq!(snap(&core.socket(), "power.awake"), json!({"on": false}));
    assert_eq!(file(&root, PROFILE), "performance\n", "nothing written");
    assert_eq!(file(&root, LIMIT_FILE), "80\n");
}

#[test]
fn the_panel_shown_reads_details_and_the_cpu_line() {
    let (_scratch, root, state) = world("panel");
    fs::write(
        state.join("power.json"),
        r#"{"charge_limit": 80, "details_open": true, "last_sleep": {"t": 1700000000, "hours": 7.6, "lost": 4.5, "deep": 0.62}}"#,
    )
    .unwrap();
    let core = start(&root, &state, &[]);
    let mut ui = core.client(Role::Ui);
    ui.call("ui.shown", json!({"surfaces": ["power"]}))
        .unwrap()
        .unwrap();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.details")["open"] == true
    });
    let d = snap(&core.socket(), "power.details");
    assert_eq!(d["charger"], "USB-C PD · 3 A");
    assert_eq!(d["capacity"], "3.30 of 4.02 Ah");
    assert!(
        d["last_sleep"]
            .as_str()
            .unwrap()
            .starts_with("−4.5% over 7 h 36 min · 0.6%/h · 62% deep, "),
        "{d}"
    );
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "power.cpu")["text"]
            .as_str()
            .is_some_and(|t| t.starts_with("CPU  ") && t.ends_with(" °C"))
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Allow {
    Power,
    Nothing,
}

const REFUSAL_WAIT: Duration = Duration::from_secs(3);
const POLL_EVERY: Duration = Duration::from_millis(20);

fn refusal_of_dev_core(
    dir: &Path,
    sysroot: &Path,
    state: &Path,
    allow: Allow,
) -> Option<(Option<i32>, String)> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mars-core"));
    command
        .args(["--profile", "dev", "--dir"])
        .arg(dir)
        .args(["--modules", "power"]);
    if allow == Allow::Power {
        command.args(["--allow", "power"]);
    }
    let mut child = command
        .env("MARS_POWER_STATE_DIR", state)
        .env("MARS_SYSROOT", sysroot)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + REFUSAL_WAIT;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let mut err = String::new();
            child
                .stderr
                .as_mut()
                .unwrap()
                .read_to_string(&mut err)
                .unwrap();
            return Some((status.code(), err));
        }
        if Instant::now() > end || dir.join("core.sock").exists() {
            child.kill().unwrap();
            child.wait().unwrap();
            fs::remove_file(dir.join("core.sock")).unwrap_or_default();
            return None;
        }
        thread::sleep(POLL_EVERY);
    }
}

#[test]
fn a_dev_core_that_may_write_refuses_a_state_dir_outside_its_own() {
    let scratch = Scratch::new("guard");
    let (dir, elsewhere) = (scratch.0.join("dev"), scratch.0.join("elsewhere"));
    fs::create_dir_all(dir.join("state")).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    let (code, err) = refusal_of_dev_core(&dir, &elsewhere, &elsewhere, Allow::Power).unwrap();
    assert_eq!(code, Some(2));
    assert!(err.contains("MARS_POWER_STATE_DIR must be inside"), "{err}");
    assert!(
        refusal_of_dev_core(&dir, &elsewhere, &elsewhere, Allow::Nothing).is_none(),
        "observing, it may read any dir"
    );
    assert!(
        refusal_of_dev_core(&dir, &elsewhere, &dir.join("state"), Allow::Power).is_none(),
        "its own scratch dir is fine"
    );
}

#[test]
fn opening_the_details_publishes_them_before_the_reply() {
    for observe in [true, false] {
        let (_scratch, root, state) = world(if observe { "open-observe" } else { "open-act" });
        fs::write(state.join("power.json"), r#"{"charge_limit": 80}"#).unwrap();
        let core = start(
            &root,
            &state,
            if observe { &["--observe"][..] } else { &[][..] },
        );
        let mut ui = core.client(Role::Ui);
        ui.sub(&["power.details"]).unwrap().unwrap();
        ui.call("ui.shown", json!({"surfaces": ["power"]}))
            .unwrap()
            .unwrap();
        eventually(Duration::from_secs(3), || {
            snap(&core.socket(), "power.details").get("open") == Some(&json!(false))
        });
        ui.call("power.details_open", json!({"on": true}))
            .unwrap()
            .unwrap();
        let mut details_first = false;
        while let Some(msg) = ui.recv_timeout(Duration::from_millis(1)).unwrap() {
            let text = serde_json::to_string(&msg).unwrap();
            details_first |= text.contains("power.details") && text.contains("capacity");
        }
        assert!(details_first, "power.details came after the reply");
        assert_eq!(snap(&core.socket(), "power.details")["open"], true);
        let saved = fs::read_to_string(state.join("power.json")).unwrap();
        assert_eq!(saved.contains("details_open"), !observe, "{saved}");
        ui.call("power.details_open", json!({"on": false}))
            .unwrap()
            .unwrap();
        assert_eq!(snap(&core.socket(), "power.details")["open"], false);
        if !observe {
            let v: Value =
                serde_json::from_str(&fs::read_to_string(state.join("power.json")).unwrap())
                    .unwrap();
            assert_eq!(v, json!({"charge_limit": 80}), "closing removes the key");
        }
    }
}

fn refusal(client: &mut Client, verb: &str, args: Value) -> String {
    client.call(verb, args).unwrap().unwrap_err().code
}
