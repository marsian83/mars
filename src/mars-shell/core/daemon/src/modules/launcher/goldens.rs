use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fs;
use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

use super::apps::Apps;
use super::apps::Uses;
use super::apps::windows_of;
use super::calc;
use super::calc::Phrasing;
use super::extras;
use super::lookup;
use super::projects::Projects;
use super::query::Index;
use super::query::Joined;
use super::query::ranked;
use super::row::Row;
use super::settings;
use super::settings::Bluetooth;
use super::settings::Chat;
use super::settings::Device;
use super::settings::Media;
use super::settings::Network;
use super::settings::Power;
use super::settings::Sink;
use super::settings::Sound;
use super::settings::Sources;
use super::settings::Vpn;
use super::settings::VpnPlace;
use super::settings::Wifi;
use super::settings_links::SettingsLinks;
use super::shortcuts;
use super::steam::Library;
use super::text;
use super::text::Letters;
use super::text::Text;
use super::text::Typos;
use super::things;
use super::things::Thing;
use super::timers;
use super::timers::Pending;
use super::when;
use crate::hub::Hub;
use crate::modules::display::NightLightNow;
use crate::modules::settings::SettingsIndex;
use crate::options::{Options, Profile};
use crate::util::desktop::{self, AppIndex};

const GOLDENS: &str = include_str!("../../../../goldens/launcher.jsonl");
const SETTINGS_INDEX: &str = include_str!("../../../../../ui/qml/settings/index.json");

struct Fixture(Value);

fn test_hub() -> Hub {
    Hub::new(&Options {
        profile: Profile::Test,
        dir: PathBuf::new(),
        socket: PathBuf::new(),
        front: PathBuf::new(),
        pidfile: PathBuf::new(),
        observe: false,
        allow: BTreeSet::new(),
        modules: None,
        die_with_parent: false,
        stall_check: Duration::from_secs(1),
    })
}

pub(super) fn fixture(st: Value) -> Box<dyn Sources> {
    Box::new(Fixture(st))
}

impl Sources for Fixture {
    fn wifi(&self) -> Option<Wifi> {
        let w = self.0.get("wifi").filter(|v| !v.is_null())?;
        Some(Wifi {
            off: w["kind"] == "off",
            connected_to: (w["kind"] == "connected")
                .then(|| w["name"].as_str().unwrap_or("").to_string()),
            networks: w["networks"]
                .as_array()?
                .iter()
                .enumerate()
                .map(|(i, n)| Network {
                    path: format!("/net/connman/iwd/0/3/{i}"),
                    name: n["name"].as_str().unwrap().into(),
                    connected: n["connected"].as_bool().unwrap(),
                    joins: n["known"].as_bool().unwrap() || n["type"] == "open",
                })
                .collect(),
        })
    }
    fn bluetooth(&self) -> Option<Bluetooth> {
        let b = self.0.get("bluetooth").filter(|v| !v.is_null())?;
        Some(Bluetooth {
            powered: b["powered"].as_bool().unwrap(),
            devices: b["devices"]
                .as_array()?
                .iter()
                .map(|d| Device {
                    path: d["path"].as_str().unwrap().into(),
                    name: d["name"].as_str().unwrap().into(),
                    what: settings::bt_kind(d["icon"].as_str()).into(),
                    paired: d["paired"].as_bool().unwrap(),
                    connected: d["connected"].as_bool().unwrap(),
                })
                .collect(),
        })
    }
    fn sound(&self) -> Option<Sound> {
        let s = self.0.get("sound")?;
        Some(Sound {
            volume: s["volume"].as_f64()?,
            muted: s["muted"].as_bool()?,
            mic_muted: s["mic_muted"].as_bool()?,
            default_sink: s["default_sink"].as_str().map(String::from),
            sinks: s["sinks"]
                .as_array()?
                .iter()
                .map(|e| Sink {
                    id: e["id"].as_str().unwrap().into(),
                    name: e["name"].as_str().unwrap().into(),
                    label: e["label"].as_str().unwrap().into(),
                    icon: e["icon"].as_str().unwrap().into(),
                    offered: e["offered"].as_bool().unwrap(),
                })
                .collect(),
        })
    }
    fn backlight(&self) -> Option<Option<i64>> {
        self.0.get("backlight").and_then(Value::as_i64).map(Some)
    }
    fn night_light(&self) -> Option<NightLightNow> {
        Some(NightLightNow {
            on: self.0["night_light"].as_bool()?,
            stated: String::new(),
        })
    }
    fn vpn(&self) -> Option<Vpn> {
        let v = self.0.get("vpn")?;
        let kind = v["state"]["alt"].as_str().unwrap_or("off");
        let mut places = Vec::new();
        for g in v["groups"].as_array().into_iter().flatten() {
            let provider = g["provider"].as_str().unwrap().to_string();
            for c in g["countries"].as_array().into_iter().flatten() {
                let (cname, cc) = (c["name"].as_str().unwrap(), c["cc"].as_str().unwrap());
                places.push(VpnPlace {
                    key: c["key"].as_str().unwrap().into(),
                    title: cname.into(),
                    words: format!("{provider} {cc}"),
                    provider: provider.clone(),
                });
                for city in c["cities"].as_array().into_iter().flatten() {
                    places.push(VpnPlace {
                        key: city["key"].as_str().unwrap().into(),
                        title: format!("{}, {cname}", city["name"].as_str().unwrap()),
                        words: format!("{provider} {cname}"),
                        provider: provider.clone(),
                    });
                }
            }
            for s in g["servers"].as_array().into_iter().flatten() {
                places.push(VpnPlace {
                    key: s["name"].as_str().unwrap().into(),
                    title: s["title"].as_str().unwrap().into(),
                    words: provider.clone(),
                    provider: provider.clone(),
                });
            }
        }
        Some(Vpn {
            up: !matches!(kind, "off" | ""),
            status: v["state"]["tooltip"]
                .as_str()
                .unwrap_or("")
                .split('\n')
                .next()
                .unwrap_or("")
                .into(),
            target: v["target"]
                .as_str()
                .map(|_| v["target_title"].as_str().unwrap_or("").to_string()),
            places,
        })
    }
    fn power(&self) -> Option<Power> {
        let p = self.0.get("power")?;
        Some(Power {
            current: p["current"].as_str()?.into(),
            choices: p["choices"]
                .as_array()?
                .iter()
                .filter_map(|c| c.as_str().map(String::from))
                .collect(),
            on_ac: p["on_ac"].as_bool()?,
        })
    }
    fn hotspot(&self) -> Option<bool> {
        self.0["hotspot"].as_bool()
    }
    fn dnd(&self) -> Option<bool> {
        self.0["dnd"].as_bool()
    }
    fn media(&self) -> Option<Media> {
        let m = self.0.get("media").filter(|v| !v.is_null())?;
        let song: Vec<&str> = [m["title"].as_str(), m["artist"].as_str()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect();
        Some(Media {
            song: song.join(" · "),
            playing: m["playing"].as_bool()?,
        })
    }
    fn chats(&self) -> Vec<(String, Vec<Chat>)> {
        self.0["chats"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|sc| {
                let chats = sc[1]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| Chat {
                        id: c["id"].as_str().unwrap().into(),
                        name: c["name"].as_str().unwrap().into(),
                        unread: c["unread"].as_i64().unwrap(),
                        calls: false,
                    })
                    .collect();
                (sc[0].as_str().unwrap().to_string(), chats)
            })
            .collect()
    }
}

fn row_json(r: &Row) -> Value {
    json!([
        r.title,
        r.kind,
        r.sub,
        (r.score * 1e9).round() / 1e9,
        r.key,
        r.glyph,
        r.icon,
        r.swatch,
        r.running,
        if r.alt {
            r.alt_hint.clone()
        } else {
            String::new()
        },
        r.confirm,
        r.prose
    ])
}

const SCORE_TOLERANCE: f64 = 1e-6;
const SUM_TOLERANCE: f64 = 1e-9;
const ROW_FIELDS: usize = 12;
const SUB_FIELD: usize = 2;
const SCORE_FIELD: usize = 3;
const KEY_FIELD: usize = 4;
const WRONG_SHOWN: usize = 25;
const AT_LEAST_CASES: usize = 6000;
const AT_LEAST_ACT_CASES: usize = 120;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TieOrder {
    AsGiven,
    ByKey,
}

fn rounded_score(row: &Value) -> f64 {
    (row[SCORE_FIELD].as_f64().unwrap() / SCORE_TOLERANCE).round()
}

fn same_rows(got: &[Row], want: &Value, ties: TieOrder) -> bool {
    let mut got: Vec<Value> = got.iter().map(row_json).collect();
    let mut want: Vec<Value> = want.as_array().unwrap().clone();
    if ties == TieOrder::ByKey {
        let order = |a: &Value, b: &Value| {
            rounded_score(b)
                .total_cmp(&rounded_score(a))
                .then_with(|| a[KEY_FIELD].as_str().cmp(&b[KEY_FIELD].as_str()))
        };
        got.sort_by(order);
        want.sort_by(order);
    }
    got.len() == want.len() && got.iter().zip(&want).all(|(got, want)| same_row(got, want))
}

fn without_age(sub: &Value) -> String {
    let sub = sub.as_str().unwrap();
    ["used ", "visited ", "played "]
        .iter()
        .find_map(|verb| sub.find(verb))
        .map_or(sub, |at| &sub[..at])
        .to_string()
}

fn same_row(got: &Value, want: &Value) -> bool {
    (0..ROW_FIELDS).all(|field| {
        if field == SCORE_FIELD {
            (got[field].as_f64().unwrap() - want[field].as_f64().unwrap()).abs() < SCORE_TOLERANCE
        } else if field == SUB_FIELD {
            without_age(&got[field]) == without_age(&want[field])
        } else {
            got[field] == want[field]
        }
    })
}

struct World {
    index: Index,
    states: Value,
    pending: Vec<Pending>,
    now: f64,
    tz: TimeZone,
}

fn remove_leftover(dir: &Path) {
    if dir.exists() {
        fs::remove_dir_all(dir).unwrap();
    }
}

fn write_apps(world: &Value, under: &Path) {
    for app in world["apps"].as_array().unwrap() {
        let path = under
            .join(app[0].as_str().unwrap())
            .join("applications")
            .join(app[1].as_str().unwrap());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, app[2].as_str().unwrap()).unwrap();
    }
}

fn write_program_stubs(world: &Value, bin: &Path) {
    fs::create_dir_all(bin).unwrap();
    for name in world["bins"].as_array().unwrap() {
        let path = bin.join(name.as_str().unwrap());
        fs::write(&path, "#!/bin/sh\n").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).unwrap();
    }
}

fn write_vscode_storage(world: &Value, storage: &Path, now: f64) {
    for (folder, files) in world["storage"].as_object().unwrap() {
        let dir = storage.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let workspace = if files[0].is_null() {
            "{not json".to_string()
        } else {
            files[0].to_string()
        };
        fs::write(dir.join("workspace.json"), workspace).unwrap();
        let database = File::create(dir.join("state.vscdb")).unwrap();
        let age = Duration::from_secs_f64(now - files[1].as_f64().unwrap());
        database.set_modified(UNIX_EPOCH + age).unwrap();
    }
}

fn world(world: &Value, states: &Value) -> World {
    static WORLDS: AtomicUsize = AtomicUsize::new(0);
    let made = WORLDS.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("mars-core-launcher-{}-{made}", process::id()));
    remove_leftover(&tmp);
    let now = world["now"].as_f64().unwrap();
    write_apps(world, &tmp);
    let frecency = tmp.join("launcher.json");
    fs::write(&frecency, world["frecency"].to_string()).unwrap();
    let bin = tmp.join("bin");
    write_program_stubs(world, &bin);
    let dirs = [tmp.join("data"), tmp.join("data2")];
    let languages = ["C".to_string()];
    let entries = desktop::all(&dirs, &languages, &[bin, PathBuf::from("/usr/bin")]);
    let vscode = AppIndex::of(&entries).app_for("com.microsoft.VSCode.desktop");
    let mut apps = Apps::load(entries, &["Hyprland".to_string()], Uses::load(&frecency));
    let windows = windows_of(&world["clients"]);
    apps.set_windows(&windows);
    let storage = tmp.join("storage");
    write_vscode_storage(world, &storage, now);
    let projects = Projects::load(&storage, "/usr", &windows, vscode.and_then(|app| app.icon));
    let pending_path = tmp.join("timers.json");
    fs::write(&pending_path, world["pending"].to_string()).unwrap();
    let pending = timers::load(&pending_path);
    let tz = TimeZone::get("Europe/Berlin").unwrap();
    let mut thing_list = settings::things(&Fixture(states["busy"].clone()));
    thing_list.extend(timers::things(&pending, now, &tz));
    let index = Index {
        apps,
        games: Library::default(),
        projects,
        things: thing_list,
        shortcuts: shortcuts::load(&world["binds"]),
        settings_links: SettingsLinks {
            index: Arc::default(),
            hub: test_hub(),
        },
        pending: pending.clone(),
        phone: None,
    };
    remove_leftover(&tmp);
    World {
        index,
        states: states.clone(),
        pending,
        now,
        tz,
    }
}

fn words_of(typed: &str) -> Vec<String> {
    text::split(&text::lower(typed))
        .into_iter()
        .map(String::from)
        .collect()
}

fn string(value: &Value) -> String {
    value.as_str().unwrap().to_string()
}

fn letters(may_scatter: &Value) -> Letters {
    if may_scatter.as_bool().unwrap() {
        Letters::MayScatter
    } else {
        Letters::Adjacent
    }
}

fn phrasing(converting: &Value) -> Phrasing {
    if converting.as_bool().unwrap() {
        Phrasing::Conversion
    } else {
        Phrasing::Other
    }
}

fn close(got: Option<f64>, want: Option<f64>, tolerance: f64) -> bool {
    match (got, want) {
        (Some(got), Some(want)) => (got - want).abs() < tolerance,
        (None, None) => true,
        _ => false,
    }
}

fn qalc_holds(input: &Value, want: &Value) -> bool {
    let typed = string(&input[0]);
    let got = if calc::wants_qalc(&typed) && calc::qalc_query(&typed).is_some() {
        calc::qalc_answer(&typed, &string(&input[1])).map(|answer| answer.show)
    } else {
        None
    };
    json!(got) == *want
}

struct Checker {
    world: World,
    things_by_state: HashMap<String, Vec<Thing>>,
}

impl Checker {
    fn new(world: World) -> Checker {
        let mut things_by_state = HashMap::new();
        for (name, state) in world.states.as_object().unwrap() {
            let mut things = settings::things(&Fixture(state.clone()));
            things.extend(timers::things(&world.pending, world.now, &world.tz));
            things_by_state.insert(name.clone(), things);
        }
        Checker {
            world,
            things_by_state,
        }
    }

    fn holds(&self, function: &str, input: &Value, want: &Value) -> bool {
        match function {
            "text_score" => {
                let got = text::text_score(
                    &string(&input[0]),
                    &Text::new(&string(&input[1])),
                    letters(&input[2]),
                    Typos::Refused,
                );
                got == want.as_f64()
            }
            "best" => {
                let words: Vec<String> = input[0].as_array().unwrap().iter().map(string).collect();
                let fields: Vec<(Text, f64)> = input[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|field| (Text::new(&string(&field[0])), field[1].as_f64().unwrap()))
                    .collect();
                let got = text::best(&words, &fields, letters(&input[2]), Typos::Refused);
                close(got, want.as_f64(), SUM_TOLERANCE)
            }
            "calc" => {
                let got = calc::answer(&string(input))
                    .map_or(Value::Null, |answer| json!([answer.show, answer.plain]));
                got == *want
            }
            "convert" => json!(calc::qalc_query(&string(input))) == *want,
            "qalc" => qalc_holds(input, want),
            "when" => self.when_holds(input, want),
            "length_text" => json!(when::length_text(input.as_f64().unwrap())) == *want,
            "left_text" => json!(when::left_text(input.as_f64().unwrap())) == *want,
            "day_text" => {
                let (at, now) = (input[0].as_f64().unwrap(), input[1].as_f64().unwrap());
                json!(when::day_text(at, now, &self.world.tz)) == *want
            }
            "timers" => self.timers_hold(input, want),
            "extras" => {
                let typed = string(&input[0]);
                let others = usize::try_from(input[1].as_u64().unwrap()).unwrap();
                let rows = extras::rows(&typed, &words_of(&typed), others);
                same_rows(&rows, want, TieOrder::AsGiven)
            }
            "lookup" => json!(lookup::prefixed(&string(input))) == *want,
            "things" => {
                let things = &self.things_by_state[&string(&input[0])];
                let rows = things::matches(things, &things::parse(&words_of(&string(&input[1]))));
                same_rows(&rows, want, TieOrder::AsGiven)
            }
            "rank" => same_rows(&self.ranked(&string(input)), want, TieOrder::ByKey),
            "act" => self.act_holds(input, want),
            other => panic!("no golden function {other}"),
        }
    }

    fn when_holds(&self, input: &Value, want: &Value) -> bool {
        let got = when::read(
            &string(&input[0]),
            input[1].as_f64().unwrap(),
            &self.world.tz,
        );
        match (got, want.is_null()) {
            (None, true) => true,
            (Some(got), false) => {
                close(Some(got.due), want["due"].as_f64(), SCORE_TOLERANCE)
                    && got.kind == want["kind"]
                    && got.label == want["label"]
                    && close(Some(got.length), want["length"].as_f64(), SUM_TOLERANCE)
                    && got.asked == want["asked"].as_bool().unwrap()
            }
            _ => false,
        }
    }

    fn timers_hold(&self, input: &Value, want: &Value) -> bool {
        let pending = if input[2].as_bool().unwrap() {
            self.world.pending.clone()
        } else {
            vec![]
        };
        let world = &self.world;
        let rows = timers::rows(
            &string(&input[0]),
            phrasing(&input[1]),
            &pending,
            world.now,
            &world.tz,
        );
        same_rows(&rows, want, TieOrder::AsGiven)
    }

    fn act_holds(&self, input: &Value, want: &Value) -> bool {
        let key = string(&input[1]);
        let thing = self.things_by_state[&string(&input[0])]
            .iter()
            .find(|thing| {
                (if thing.key.is_empty() {
                    &thing.title
                } else {
                    &thing.key
                }) == &key
            });
        match (thing, input[2].as_i64()) {
            (Some(thing), None) => thing.act.wire() == *want,
            (Some(thing), Some(percent)) => thing.level_act.is_some_and(|level| {
                level.to_percent(u8::try_from(percent).unwrap()).wire() == *want
            }),
            (None, _) => false,
        }
    }

    fn ranked(&self, typed: &str) -> Vec<Row> {
        ranked(
            typed,
            &self.world.index,
            Joined {
                slow: &[],
                pages: &[],
                tabs: &[],
            },
            self.world.now,
            &self.world.tz,
        )
    }

    fn what_rust_gave(&self, function: &str, input: &Value) -> String {
        match function {
            "rank" => {
                let rows: Vec<Value> = self.ranked(&string(input)).iter().map(row_json).collect();
                serde_json::to_string(&rows).unwrap()
            }
            "calc" => format!("{:?}", calc::answer(&string(input))),
            _ => String::new(),
        }
    }

    fn assert_projects_open_a_terminal_in_their_folder(&self) {
        let rows = self.ranked("code");
        let with_folder: Vec<&Row> = rows
            .iter()
            .filter(|row| row.alt && row.alt_hint == "terminal")
            .collect();
        assert!(!with_folder.is_empty());
        for row in with_folder {
            let act = row.alt_act.as_ref().unwrap().wire();
            let step = &act["steps"][0];
            assert_eq!(
                (
                    step["do"].as_str(),
                    &step["args"]["terminal"],
                    &step["args"]["argv"]
                ),
                (Some("spawn.cmd"), &json!(true), &json!([]))
            );
            assert!(
                step["args"]["folder"].as_str().unwrap().starts_with('/'),
                "{act}"
            );
        }
    }
}

#[derive(Default)]
struct Tally {
    cases: usize,
    by_function: BTreeMap<String, (usize, usize)>,
    wrong: Vec<String>,
}

impl Tally {
    fn summary(&self) -> String {
        let parts: Vec<String> = self
            .by_function
            .iter()
            .map(|(function, (cases, wrong))| format!("{function} {}/{cases}", cases - wrong))
            .collect();
        parts.join(", ")
    }
}

fn golden_checker(lines: &[Value]) -> Checker {
    let world_line = lines.iter().find(|line| line["fn"] == "world").unwrap();
    let states_line = lines.iter().find(|line| line["fn"] == "states").unwrap();
    Checker::new(world(&world_line["in"], &states_line["in"]))
}

fn golden_lines() -> Vec<Value> {
    GOLDENS
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn is_setting(row: &Row) -> bool {
    row.key.starts_with("setting:")
}

fn titles_of(rows: &[Row]) -> Vec<String> {
    rows.iter().map(|row| row.title.clone()).collect()
}

#[test]
fn settings_rows_from_the_real_index_stay_below_apps() {
    let mut checker = golden_checker(&golden_lines());
    checker.world.index.settings_links.index =
        Arc::new(SettingsIndex::parse(SETTINGS_INDEX).unwrap());
    let terminal = checker.ranked("terminal");
    let last_app = terminal.iter().rposition(|row| row.key.starts_with("app:"));
    let first_setting = terminal.iter().position(is_setting);
    assert!(
        matches!((last_app, first_setting), (Some(app), Some(setting)) if app < setting),
        "{:?}",
        titles_of(&terminal)
    );
    assert!(
        terminal
            .first()
            .is_some_and(|row| row.key.starts_with("app:")),
        "{:?}",
        titles_of(&terminal)
    );
    let zen = checker.ranked("zen");
    assert!(
        zen.iter()
            .any(|row| is_setting(row) && row.title == "Colours"),
        "{:?}",
        titles_of(&zen)
    );
    let blur = checker.ranked("settings blur");
    assert!(
        blur.first()
            .is_some_and(|row| is_setting(row) && row.title == "Blur"),
        "{:?}",
        titles_of(&blur)
    );
}

#[test]
fn the_launcher_python_goldens_hold() {
    let lines = golden_lines();
    let checker = golden_checker(&lines);
    let mut tally = Tally::default();
    for case in &lines {
        let (function, input, want) = (case["fn"].as_str().unwrap(), &case["in"], &case["out"]);
        if matches!(function, "world" | "states") {
            continue;
        }
        let holds = checker.holds(function, input, want);
        let counts = tally.by_function.entry(function.to_string()).or_default();
        counts.0 += 1;
        if !holds {
            counts.1 += 1;
            if tally.wrong.len() < WRONG_SHOWN {
                let got = checker.what_rust_gave(function, input);
                tally.wrong.push(format!(
                    "{function}({input}):\n   Python: {want}\n   Rust:   {got}"
                ));
            }
        }
        tally.cases += 1;
    }
    assert!(tally.cases > AT_LEAST_CASES, "{}", tally.cases);
    checker.assert_projects_open_a_terminal_in_their_folder();
    let act_cases = tally.by_function.get("act").map_or(0, |(cases, _)| *cases);
    assert!(act_cases > AT_LEAST_ACT_CASES, "{:?}", tally.by_function);
    assert!(
        tally.wrong.is_empty(),
        "differ ({}):\n{}",
        tally.summary(),
        tally.wrong.join("\n")
    );
}
