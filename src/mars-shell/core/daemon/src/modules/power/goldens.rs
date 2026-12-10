use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::thread::JoinHandle;

use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::info::{self, Eta, ReadTime};
use super::sys::{Charger, SwitchState, Sys};
use super::view;
use super::{PanelMemory, Rendered, Want, read_all, render};
use crate::util::charge::Levels;
use crate::util::package_energy::published_socket;
use crate::util::py;

const GOLDENS: &str = include_str!("../../../../goldens/power.jsonl");
const RECORDED_BATTERY_PREFIX: &str = "BAT";
const RECORDED_PACKAGE_ZONE: &str = "sys/class/powercap/intel-rapl:0";

fn tz() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap()
}

struct World {
    dir: PathBuf,
}

impl World {
    fn new(tag: &str) -> World {
        let dir = env::temp_dir().join(format!("mars-core-power-{tag}-{}", process::id()));
        World { dir }
    }

    fn root(&self) -> PathBuf {
        self.dir.join("root")
    }

    fn state(&self) -> PathBuf {
        self.dir.join("state")
    }

    fn sys(&self) -> Sys {
        Sys::new(self.root(), self.state(), self.state())
    }

    fn build(
        &self,
        files: &[&Map<String, Value>],
        state: Option<&str>,
        history: &[Value],
        health: &[Value],
    ) {
        fs::remove_dir_all(&self.dir).unwrap_or_default();
        for d in [
            "sys/class/power_supply",
            "sys/class/hwmon",
            "sys/class/typec",
        ] {
            fs::create_dir_all(self.root().join(d)).unwrap();
        }
        fs::create_dir_all(self.state()).unwrap();
        for map in files {
            for (relative, text) in *map {
                let path = self.root().join(relative);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                match text.as_str() {
                    Some(text) => fs::write(&path, text).unwrap(),
                    None => fs::create_dir_all(&path).unwrap(),
                }
            }
        }
        if let Some(state) = state {
            fs::write(self.state().join("power.json"), state).unwrap();
        }
        let lines = |entries: &[Value]| -> String {
            entries
                .iter()
                .flat_map(|line| [line.as_str().unwrap(), "\n"])
                .collect()
        };
        if !history.is_empty() {
            fs::write(self.state().join("power-history.jsonl"), lines(history)).unwrap();
        }
        if !health.is_empty() {
            fs::write(self.state().join("power-health.jsonl"), lines(health)).unwrap();
        }
        type_the_recorded_batteries(&self.root());
    }
}

pub(super) fn type_the_recorded_batteries(root: &Path) {
    for battery in recorded_batteries(root) {
        let kind = battery.join("type");
        if !kind.exists() {
            fs::write(kind, "Battery\n").unwrap();
        }
    }
}

fn recorded_batteries(root: &Path) -> Vec<PathBuf> {
    fs::read_dir(root.join("sys/class/power_supply"))
        .unwrap()
        .flatten()
        .filter(|supply| {
            supply
                .file_name()
                .to_string_lossy()
                .starts_with(RECORDED_BATTERY_PREFIX)
        })
        .map(|supply| supply.path())
        .collect()
}

fn recorded_with_a_second_battery_ignored(root: &Path) -> bool {
    recorded_batteries(root)
        .iter()
        .filter(|battery| battery.join("capacity").exists())
        .count()
        > 1
}

impl World {
    fn serve_recorded_package(&self) -> Option<JoinHandle<()>> {
        let zone = self.root().join(RECORDED_PACKAGE_ZONE);
        let microjoules = fs::read_to_string(zone.join("energy_uj")).ok()?;
        let wraps_at =
            fs::read_to_string(zone.join("max_energy_range_uj")).unwrap_or_else(|_| "0".to_owned());
        let reply = format!(
            "intel-rapl:0 package-0 {} {}\n",
            microjoules.trim(),
            wraps_at.trim()
        );
        let socket = published_socket(&self.root());
        fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let listener = UnixListener::bind(socket).unwrap();
        Some(thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(reply.as_bytes()).unwrap();
        }))
    }
}

impl Drop for World {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap_or_default();
    }
}

fn or_null(text: Option<String>) -> Value {
    text.map_or(Value::Null, Value::from)
}

fn cases() -> impl Iterator<Item = Value> {
    GOLDENS
        .lines()
        .map(|l| serde_json::from_str(l).expect("a golden line"))
}

#[test]
fn hours_etas_and_sleep_rates() {
    let mut n = 0;
    for c in cases() {
        match c["case"].as_str() {
            Some("rate") => {
                let (lost, hours) = (c["lost"].as_f64().unwrap(), c["hours"].as_f64().unwrap());
                assert_eq!(
                    info::sleep_rate(lost, hours).map_or(Value::Null, Value::from),
                    c["rate"],
                    "{c}"
                );
                assert_eq!(info::sleep_drained(lost, hours), c["drained"], "{c}");
                n += 1;
            }
            Some("tooltip") => {
                assert_eq!(
                    view::cpu_tooltip(c["load"].as_f64().unwrap(), c["temp"].as_f64()),
                    c["out"],
                    "{c}"
                );
                n += 1;
            }
            _ => {}
        }
    }
    assert!(n > 30, "{n}");
}

#[test]
fn chargers() {
    let w = World::new("charger");
    let mut n = 0;
    for c in cases().filter(|c| c["case"] == "charger") {
        w.build(&[c["files"].as_object().unwrap()], None, &[], &[]);
        let got = w.sys().charger().map_or(
            Value::Null,
            |Charger {
                 power_delivery,
                 label,
             }| json!({"pd": power_delivery, "label": label}),
        );
        assert_eq!(got, c["out"], "{}", c["files"]);
        n += 1;
    }
    assert_eq!(n, 20);
}

#[test]
fn health_trends() {
    let w = World::new("trend");
    let mut n = 0;
    for c in cases().filter(|c| c["case"] == "trend") {
        w.build(&[], None, &[], c["health"].as_array().unwrap());
        let today = view::today(c["wall"].as_f64().unwrap(), &tz());
        let got = view::health_trend(&w.sys().load_jsonl("power-health.jsonl"), today);
        assert_eq!(or_null(got), c["out"], "{c}");
        n += 1;
    }
    assert_eq!(n, 18);
}

#[test]
fn last_sleep_rows() {
    let mut n = 0;
    for c in cases().filter(|c| c["case"] == "sleep") {
        let got = view::sleep_text(
            Some(&c["record"]).filter(|r| !r.is_null()),
            c["wall"].as_f64().unwrap(),
            &tz(),
        );
        assert_eq!(or_null(got), c["out"], "{c}");
        n += 1;
    }
    assert_eq!(n, 100);
}

#[derive(Default)]
struct Panel {
    glyph: Value,
    pct: Value,
    footer: Value,
    bar: Vec<&'static str>,
    rows: Option<BTreeMap<String, Value>>,
    history_len: usize,
}

fn topic(out: &Rendered, name: &str) -> Option<Value> {
    out.states
        .iter()
        .find(|(topic, _)| *topic == name)
        .map(|(_, value)| value.clone())
}

fn bar_icon(battery: &Value) -> Value {
    if battery["present"] != true {
        return Value::Null;
    }
    let mut classes = vec![battery["class"].clone()];
    if battery["critical"] == true {
        classes.push("critical".into());
    } else if battery["low"] == true {
        classes.push("warning".into());
    }
    json!([battery["glyph"], battery["battery"], classes])
}

const DETAIL_ROWS: [&str; 3] = ["charger", "sleep", "capacity"];

impl Panel {
    fn show_battery(&mut self, battery: &Value) {
        if battery["present"] != true {
            return;
        }
        self.glyph = battery["panel_glyph"].clone();
        self.pct = format!("{}%", battery["battery"]).into();
        self.footer = battery["footer"].clone();
        self.bar = [
            ("charging", battery["charging"] == true),
            ("low", battery["low"] == true),
        ]
        .into_iter()
        .filter_map(|(class, on)| on.then_some(class))
        .collect();
    }

    fn show_details(&mut self, details: &Value) {
        self.rows = Some(
            DETAIL_ROWS
                .iter()
                .map(|row| {
                    let key = if *row == "sleep" { "last_sleep" } else { row };
                    ((*row).to_string(), details[key].clone())
                })
                .collect(),
        );
        self.history_len = details["history"].as_array().unwrap().len();
    }

    fn widgets(&self) -> Value {
        json!({"glyph": self.glyph, "pct": self.pct, "footer": self.footer, "bar": self.bar})
    }

    fn detail_widgets(&self, got: &mut Value) {
        let rows = self.rows.clone().unwrap_or_else(|| {
            DETAIL_ROWS
                .iter()
                .map(|row| ((*row).to_string(), Value::Null))
                .collect()
        });
        got["rows"] = json!(rows);
        got["graph"] = if self.rows.is_some() {
            (self.history_len >= 2).into()
        } else {
            Value::Null
        };
        got["hist_len"] = self.history_len.into();
    }
}

fn mode_widgets(got: &mut Value, mode: &Value, out: &Rendered) {
    let profiles = mode["profiles"].as_array().unwrap();
    if profiles.is_empty() {
        return;
    }
    got["note"] = mode["note"].clone();
    got["cpu"] = topic(out, "power.cpu").map_or(Value::Null, |v| v["text"].clone());
    got["active"] = profiles
        .iter()
        .filter(|p| p["id"] == mode["current"])
        .map(|p| p["id"].clone())
        .collect();
}

fn limit_widgets(limit: &Value) -> Value {
    json!([
        format!("{}%", limit["limit"]),
        limit["hint"],
        limit["once_shown"],
        limit["once"]
    ])
}

fn switch_widgets(switches: &[SwitchState]) -> Value {
    let by_id: Map<String, Value> = switches
        .iter()
        .map(|s| (s.id.to_string(), Value::from(s.on)))
        .collect();
    by_id.into()
}

struct Scenario {
    case: Value,
    eta: Eta,
    memory: PanelMemory,
    panel: Panel,
}

impl Scenario {
    fn new(case: Value) -> Scenario {
        Scenario {
            case,
            eta: Eta::default(),
            memory: PanelMemory::default(),
            panel: Panel::default(),
        }
    }

    fn build_step(&self, w: &World, step: &Value) {
        w.build(
            &[
                self.case["base"].as_object().unwrap(),
                step["files"].as_object().unwrap(),
            ],
            self.case["state"].as_str(),
            self.case["history"].as_array().unwrap(),
            self.case["health"].as_array().unwrap(),
        );
    }

    fn check_step(&mut self, w: &World, step: &Value, tz: &TimeZone) {
        let at = ReadTime {
            mono: step["mono"].as_f64().unwrap(),
            wall: step["wall"].as_f64().unwrap(),
        };
        let package_service = w.serve_recorded_package();
        let sys = w.sys();
        let want = Want {
            panel: true,
            history: self.memory.history_due(at.mono),
            details: None,
        };
        let r = read_all(&sys, &mut self.eta, want, tz, at);
        if let Some(service) = package_service {
            service.join().unwrap();
        }
        let what = format!(
            "scenario {} at {}: {}",
            self.case["scenario"], at.mono, step["files"]
        );
        let mut expected_info = step["info"].clone();
        if let Some(info) = expected_info.as_object_mut() {
            info.remove("detail");
        }
        assert_eq!(
            r.info.as_ref().map_or(Value::Null, info::Info::json),
            expected_info,
            "info, {what}"
        );
        let has_limit = r.limit_supported;
        let switches = r.switches.clone();
        let out = render(r, &mut self.memory, tz, at, Levels::default());
        let battery = topic(&out, "power.battery").unwrap();
        let mut expected_bar = step["bar"].clone();
        if let Some(bar) = expected_bar.as_array_mut() {
            bar.truncate(3);
        }
        assert_eq!(bar_icon(&battery), expected_bar, "bar, {what}");
        self.panel.show_battery(&battery);
        let mut got = self.panel.widgets();
        mode_widgets(&mut got, &topic(&out, "power.mode").unwrap(), &out);
        if has_limit {
            got["limit"] = limit_widgets(&topic(&out, "power.limit").unwrap());
        }
        got["switches"] = switch_widgets(&switches);
        if let Some(details) = topic(&out, "power.details") {
            self.panel.show_details(&details);
        }
        if sys.load_state().get("details_open").is_some_and(py::truthy) {
            self.panel.detail_widgets(&mut got);
        }
        let mut expected_panel = step["panel"].clone();
        expected_panel.as_object_mut().unwrap().remove("detail");
        assert_eq!(got, expected_panel, "panel, {what}");
    }
}

#[test]
fn readings_against_the_panel_and_the_bar() {
    let w = World::new("steps");
    let tz = tz();
    let mut scenario = Scenario::new(Value::Null);
    let mut steps = 0;
    for c in cases() {
        match c["case"].as_str() {
            Some("scenario") => scenario = Scenario::new(c),
            Some("step") => {
                scenario.build_step(&w, &c);
                if recorded_with_a_second_battery_ignored(&w.root()) {
                    continue;
                }
                scenario.check_step(&w, &c, &tz);
                steps += 1;
            }
            _ => {}
        }
    }
    assert!(steps > 250, "{steps}");
}

#[test]
fn the_recorded_tree_reads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../daemon/tests/fixtures/sysroot");
    let nowhere = env::temp_dir().join("mars-core-power-none");
    let sys = Sys::new(root, nowhere.clone(), nowhere);
    let mut eta = Eta::default();
    let at = ReadTime {
        mono: 1000.0,
        wall: 1_794_600_000.0,
    };
    let i = info::battery_info(&sys, &mut eta, at).unwrap();
    assert_eq!(i.capacity, 79);
    assert!(sys.on_ac());
    assert_eq!(
        sys.profile_choices(),
        ["low-power", "quiet", "balanced", "performance"]
    );
    assert_eq!(
        sys.charger(),
        Some(Charger {
            power_delivery: true,
            label: "USB-C PD · 3 A".into()
        })
    );
    assert_eq!(sys.firmware_switches().len(), 2);
}
