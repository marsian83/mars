#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fmt::Write;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use common::Bus;
use common::BusKind;
use common::Core;
use common::next;
use common::remove_dir_if_present;
use common::snap;
use common::user_manager::FakeUserManager;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use mars_core_proto::{Msg, Role};
use serde_json::Value;
use serde_json::json;
use sha1::Digest;
use sha1::Sha1;

const SLOW_AFTER_TYPING_STOPS: Duration = Duration::from_millis(250);
const POLL: Duration = Duration::from_millis(50);

const FIREFOX_ENTRY: &str =
    "[Desktop Entry]\nType=Application\nName=Firefox\nExec=sh\nIcon=firefox\n";
const FILES_ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Files\nExec=sh\n";
const MARS_SOUNDS: &str = "name = \"Mars · Belén\"\ndir = \"/usr/share/sounds/mars-belen/stereo\"\n[sounds]\n\"alarm-clock-elapsed\" = \"alarm-clock-elapsed.oga\"\n";

fn write_program(program: &Path, script: &str) {
    fs::write(program, script).unwrap();
    let mut permissions = fs::metadata(program).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(program, permissions).unwrap();
}

fn fake_qalc(bin: &Path, delay_secs: &str) {
    let script = format!("#!/bin/sh\nsleep {delay_secs}\necho \"= 3.107 mi ($2)\"\n");
    write_program(&bin.join("qalc"), &script);
}

fn world(name: &str, qalc_delay_secs: &str) -> (PathBuf, Vec<(String, String)>) {
    let dir = env::temp_dir().join(format!("mars-core-launcher-{}-{name}", process::id()));
    remove_dir_if_present(&dir);
    let apps = dir.join("data/applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(apps.join("firefox.desktop"), FIREFOX_ENTRY).unwrap();
    fs::write(apps.join("files.desktop"), FILES_ENTRY).unwrap();
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fake_qalc(&bin, qalc_delay_secs);
    record_definition(&dir.join("http"));
    let path_in = |sub: &str| dir.join(sub).display().to_string();
    let variables = vec![
        ("XDG_DATA_HOME".to_string(), path_in("data")),
        ("XDG_DATA_DIRS".to_string(), path_in("none")),
        ("XDG_CONFIG_HOME".to_string(), path_in("config")),
        (
            "HYPRLAND_INSTANCE_SIGNATURE".to_string(),
            "none".to_string(),
        ),
        ("PATH".to_string(), format!("{}:/usr/bin", bin.display())),
        ("MARS_CORE_HTTP_REPLAY".to_string(), path_in("http")),
    ];
    (dir, variables)
}

fn record_definition(http: &Path) {
    fs::create_dir_all(http).unwrap();
    let url = "https://api.dictionaryapi.dev/api/v2/entries/en/word";
    let mut name = String::new();
    for byte in Sha1::digest(url.as_bytes()) {
        write!(name, "{byte:02x}").expect("writing to a String can't fail");
    }
    name.push_str(".json");
    let body = json!([{"meanings": [{"partOfSpeech": "noun", "definitions": [{"definition": "A unit of language."}]}]}]);
    let recorded = json!({"status": 200, "body": body.to_string()});
    fs::write(http.join(name), recorded.to_string()).unwrap();
}

fn start_core(modules: &str, variables: &[(String, String)], extra: &[&str]) -> Core {
    let variables: Vec<(&str, &str)> = variables
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let mut args = vec!["--modules", modules];
    args.extend_from_slice(extra);
    Core::start_with(&args, &variables)
}

fn start(name: &str, qalc_delay_secs: &str, extra: &[&str]) -> (Core, PathBuf) {
    let (dir, variables) = world(name, qalc_delay_secs);
    (start_core("launcher", &variables, extra), dir)
}

struct Results {
    client: Client,
    mirror: Mirror,
}

impl Results {
    fn follow(core: &Core) -> Results {
        let mut client = core.client(Role::Ctl);
        client.sub(&["launcher.results"]).unwrap().unwrap();
        let mut mirror = Mirror::new();
        while !mirror.ready("launcher.results") {
            mirror
                .apply(&next(&mut client, Duration::from_secs(3)))
                .unwrap();
        }
        Results { client, mirror }
    }

    fn current(&self) -> &Value {
        self.mirror.get("launcher.results").unwrap()
    }

    fn apply_next_within(&mut self, wait: Duration) -> bool {
        let Some(message) = self.client.recv_timeout(wait).unwrap() else {
            return false;
        };
        self.mirror.apply(&message).unwrap();
        true
    }

    #[track_caller]
    fn until(&mut self, secs: u64, holds: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let results = self.current().clone();
            if holds(&results) {
                return results;
            }
            assert!(Instant::now() < end, "not in {secs} s: {results}");
            self.apply_next_within(POLL);
        }
    }
}

fn titles(results: &Value) -> Vec<String> {
    results["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["title"].as_str().unwrap().to_string())
        .collect()
}

fn activate(ui: &mut Client, args: Value) -> Value {
    ui.call("launcher.activate", args).unwrap().unwrap()
}

fn refused_code(ui: &mut Client, args: Value) -> String {
    ui.call("launcher.activate", args)
        .unwrap()
        .unwrap_err()
        .code
}

#[test]
fn typing_gives_ranked_rows_for_its_generation() {
    let (core, dir) = start("typing", "0", &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    ui.fire("launcher.query", json!({"gen": 1, "text": "fire"}))
        .unwrap();
    let shown = results.until(3, |shown| shown["gen"] == 1);
    assert_eq!(titles(&shown)[0], "Firefox");
    let row = &shown["rows"][0];
    assert_eq!(
        (row["id"].as_str(), row["caption"].as_str()),
        (Some("app:firefox.desktop"), Some("Application"))
    );
    assert_eq!(row["lead"]["icons"], json!(["firefox"]));
    ui.fire("launcher.query", json!({"gen": 2, "text": "2^10"}))
        .unwrap();
    let shown = results.until(3, |shown| shown["gen"] == 2);
    assert_eq!(shown["rows"][0]["title"], "1,024");
    assert_eq!(
        shown["rows"][0]["caption"],
        "Calculator   ⇧↵ open in Calculator"
    );
    assert_eq!(shown["pending"], false);
    let replied = ui
        .call("launcher.query", json!({"gen": 3, "text": "files"}))
        .unwrap();
    assert!(replied.is_ok());
    remove_dir_if_present(&dir);
}

#[test]
fn the_activity_row_answers_activity_and_task_manager() {
    let (core, dir) = start("activity", "0", &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    for (generation, text) in [(1, "activity"), (2, "task manager")] {
        ui.fire("launcher.query", json!({"gen": generation, "text": text}))
            .unwrap();
        let shown = results.until(5, |shown| shown["gen"] == generation);
        assert!(
            row(&shown, "thing:settings:activity").is_some(),
            "{text}: {shown}"
        );
    }
    remove_dir_if_present(&dir);
}

const HALF_LIFE_SHORTCUT: &str = "[Desktop Entry]\nType=Application\nName=Half-Life\nExec=steam steam://rungameid/70\nIcon=steam_icon_70\n";
const HALF_LIFE_MANIFEST: &str =
    "\"AppState\"\n{\n\t\"appid\"\t\t\"70\"\n\t\"name\"\t\t\"Half-Life\"\n}\n";

fn install_half_life(dir: &Path) {
    let steam = dir.join("data/Steam");
    fs::create_dir_all(steam.join("steamapps")).unwrap();
    let folders = format!(
        "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
        steam.display()
    );
    fs::write(steam.join("steamapps/libraryfolders.vdf"), folders).unwrap();
    fs::write(
        steam.join("steamapps/appmanifest_70.acf"),
        HALF_LIFE_MANIFEST,
    )
    .unwrap();
    fs::write(
        dir.join("data/applications/Half-Life.desktop"),
        HALF_LIFE_SHORTCUT,
    )
    .unwrap();
    write_program(&dir.join("bin/steam"), "#!/bin/sh\n");
}

#[test]
fn a_steam_game_is_one_row_from_the_library_in_place_of_its_shortcut() {
    let (dir, variables) = world("steam", "0");
    install_half_life(&dir);
    let core = start_core("launcher", &variables, &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    ui.fire("launcher.query", json!({"gen": 1, "text": "half"}))
        .unwrap();
    let shown = results.until(3, |shown| shown["gen"] == 1);
    let half_lifes: Vec<&Value> = shown["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["title"] == "Half-Life")
        .collect();
    assert_eq!(half_lifes.len(), 1, "{shown}");
    assert_eq!(
        (
            half_lifes[0]["id"].as_str(),
            half_lifes[0]["caption"].as_str()
        ),
        (Some("steam:70"), Some("Game"))
    );
    assert_eq!(half_lifes[0]["lead"]["icons"], json!(["steam_icon_70"]));
    drop(core);
    remove_dir_if_present(&dir);
}

#[test]
fn a_conversion_is_answered_after_typing_stops() {
    let (core, dir) = start("convert", "0", &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    let typed_at = Instant::now();
    ui.fire("launcher.query", json!({"gen": 7, "text": "5 km to mi"}))
        .unwrap();
    let shown = results.until(3, |shown| shown["gen"] == 7);
    assert_eq!(shown["pending"], true, "the slow side will answer");
    let shown = results.until(4, |shown| shown["gen"] == 7 && shown["pending"] == false);
    assert!(
        typed_at.elapsed() >= SLOW_AFTER_TYPING_STOPS,
        "asked only once typing stopped: {:?}",
        typed_at.elapsed()
    );
    assert_eq!(
        shown["rows"][0]["title"], "3.107 mi (5 km to -mi)",
        "qalc's line, asked as qalc should read it"
    );
    assert_eq!(shown["keep"], true, "the selection stays where it was");
    remove_dir_if_present(&dir);
}

#[test]
fn a_slow_answer_to_an_old_query_is_dropped() {
    const QALC_RUNNING: Duration = Duration::from_millis(400);
    const TYPING_ANSWERED_WITHIN: Duration = Duration::from_millis(150);
    const QALC_DONE_WITHIN: Duration = Duration::from_millis(1200);
    const WATCH_POLL: Duration = Duration::from_millis(100);
    let (core, dir) = start("stale", "0.6", &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    ui.fire("launcher.query", json!({"gen": 1, "text": "5 km to mi"}))
        .unwrap();
    thread::sleep(QALC_RUNNING);
    let typed_at = Instant::now();
    ui.fire("launcher.query", json!({"gen": 2, "text": "fire"}))
        .unwrap();
    let shown = results.until(3, |shown| shown["gen"] == 2);
    assert!(
        typed_at.elapsed() < TYPING_ANSWERED_WITHIN,
        "typing goes on while qalc runs: {:?}",
        typed_at.elapsed()
    );
    assert_eq!(titles(&shown)[0], "Firefox");
    let end = Instant::now() + QALC_DONE_WITHIN;
    while Instant::now() < end {
        if results.apply_next_within(WATCH_POLL) {
            let shown = results.current();
            assert_eq!(shown["gen"], 2, "{shown}");
            assert!(
                !titles(shown).iter().any(|title| title.contains("mi")),
                "{shown}"
            );
        }
    }
    remove_dir_if_present(&dir);
}

#[test]
fn a_burst_of_keystrokes_ends_on_the_last() {
    let (core, dir) = start("burst", "0", &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    let typed = "firefox private window";
    for typed_so_far in 1..=typed.len() {
        let query = json!({"gen": typed_so_far, "text": &typed[..typed_so_far]});
        ui.fire("launcher.query", query).unwrap();
    }
    let shown = results.until(3, |shown| shown["gen"] == typed.len());
    assert!(shown["rows"].is_array());
    remove_dir_if_present(&dir);
}

#[test]
fn a_lookup_answers_once_typing_stops_and_observing_refuses_enter() {
    let (core, dir) = start("refused", "0", &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    ui.fire("launcher.query", json!({"gen": 4, "text": ":def word"}))
        .unwrap();
    let shown = results.until(3, |shown| shown["gen"] == 4);
    assert_eq!(
        (
            shown["pending"].as_bool(),
            shown["rows"].as_array().unwrap().len()
        ),
        (Some(true), 0)
    );
    let shown = results.until(3, |shown| shown["gen"] == 4 && shown["pending"] == false);
    assert_eq!(shown["rows"][0]["title"], "A unit of language.");
    assert_eq!(shown["rows"][0]["caption"], "Noun");
    let code = refused_code(&mut ui, json!({"gen": 4, "row": "app:firefox.desktop"}));
    assert_eq!(code, "not_found", "not a row of gen 4's");
    let (observing, observing_dir) = start("observe", "0", &["--observe"]);
    let mut ui = observing.client(Role::Ui);
    assert_eq!(
        refused_code(&mut ui, json!({"gen": 1, "row": "x"})),
        "denied"
    );
    remove_dir_if_present(&dir);
    remove_dir_if_present(&observing_dir);
}

const HTOP_ENTRY: &str =
    "[Desktop Entry]\nType=Application\nName=Htop\nExec=htop %F\nTerminal=true\n";
const NEW_WINDOW_ACTION: &str =
    "Actions=new-window;\n[Desktop Action new-window]\nName=New Private Window\nExec=sh\n";

fn enter_on_first_row(
    ui: &mut Client,
    results: &mut Results,
    generation: i64,
    text: &str,
) -> Value {
    ui.fire("launcher.query", json!({"gen": generation, "text": text}))
        .unwrap();
    let shown = results.until(3, |shown| shown["gen"] == generation);
    let id = shown["rows"][0]["id"].clone();
    activate(ui, json!({"gen": generation, "row": id}))
}

const STARTED_PROGRAMS: [&str; 3] = ["sh ", "xdg-terminal-exec -e ", "xdg-open "];

fn launched(bin: &Path) -> Vec<String> {
    common::calls(bin)
        .into_iter()
        .filter(|call| {
            STARTED_PROGRAMS
                .iter()
                .any(|program| call.starts_with(program))
        })
        .collect()
}

fn scoped_apps(user_manager: &FakeUserManager) -> Vec<String> {
    user_manager
        .scopes()
        .into_iter()
        .map(|scope| {
            let app = scope.unit.strip_prefix("app-Hyprland-").unwrap();
            app.rsplit_once('-').unwrap().0.to_string()
        })
        .collect()
}

fn uses_of(core: &Core, app: &str) -> usize {
    let file = core.dir.join("state/mars/launcher.json");
    fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|saved| saved["uses"][app].as_array().map(Vec::len))
        .unwrap_or(0)
}

#[test]
fn an_app_starts_through_spawn_and_counts_as_used() {
    let (dir, mut variables) = world("apps", "0");
    let apps = dir.join("data/applications");
    fs::write(apps.join("htop.desktop"), HTOP_ENTRY).unwrap();
    fs::write(
        apps.join("firefox.desktop"),
        format!("{FIREFOX_ENTRY}{NEW_WINDOW_ACTION}"),
    )
    .unwrap();
    let bin = dir.join("bin");
    for program in ["htop", "sh", "xdg-terminal-exec"] {
        common::logging_script(&bin, program, "");
    }
    let user_manager = FakeUserManager::start();
    variables.push((
        "DBUS_SESSION_BUS_ADDRESS".into(),
        user_manager.address().into(),
    ));
    variables.push(("XDG_CURRENT_DESKTOP".into(), "Hyprland".into()));
    let core = start_core("launcher,spawn", &variables, &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);

    let did = enter_on_first_row(&mut ui, &mut results, 1, "firefox");
    assert_eq!(
        did,
        json!({"close": true, "do": {"steps": [{"do": "spawn.app", "args": {"desktop_id": "firefox.desktop"}}]}})
    );
    enter_on_first_row(&mut ui, &mut results, 2, "private window");
    enter_on_first_row(&mut ui, &mut results, 3, "htop");
    common::eventually(Duration::from_secs(3), || launched(&bin).len() == 3);
    let mut started = launched(&bin);
    started.sort();
    assert_eq!(started, ["sh ", "sh ", "xdg-terminal-exec -e htop"]);
    let mut scoped = scoped_apps(&user_manager);
    scoped.sort();
    assert_eq!(scoped, ["firefox", "firefox", r"xdg\x2dterminal\x2dexec"]);
    common::eventually(common::SAVED_WITHIN, || {
        (
            uses_of(&core, "firefox.desktop"),
            uses_of(&core, "htop.desktop"),
        ) == (2, 1)
    });
    drop(core);
    remove_dir_if_present(&dir);
}

fn start_things(name: &str, extra: &[&str]) -> (Core, PathBuf) {
    let (dir, mut variables) = world(name, "0");
    let light = dir.join("sys/sys/class/backlight/intel_backlight");
    fs::create_dir_all(&light).unwrap();
    fs::write(light.join("brightness"), "200\n").unwrap();
    fs::write(light.join("max_brightness"), "400\n").unwrap();
    common::logging_script(&dir.join("bin"), "brightnessctl", "");
    fs::create_dir_all(dir.join("run")).unwrap();
    fs::write(dir.join("run/mars-nightlight.state"), NIGHT_LIGHT_ON).unwrap();
    variables.push(("MARS_SYSROOT".into(), dir.join("sys").display().to_string()));
    variables.push((
        "XDG_STATE_HOME".into(),
        dir.join("state").display().to_string(),
    ));
    variables.push((
        "XDG_RUNTIME_DIR".into(),
        dir.join("run").display().to_string(),
    ));
    (start_core("launcher,display", &variables, extra), dir)
}

fn row<'results>(results: &'results Value, id: &str) -> Option<&'results Value> {
    results["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
}

fn show_launcher(ui: &mut Client) {
    ui.call("ui.shown", json!({"surfaces": ["launcher"]}))
        .unwrap()
        .unwrap();
}

const NIGHT_LIGHT_ON: &str = "on=1 until=0 until_is=none held=0 sunset=0 sunrise=0 place=0\n";
const NIGHT_LIGHT_OFF: &str = "on=0 until=0 until_is=none held=0 sunset=0 sunrise=0 place=0\n";

fn night_light_row_follows_its_state(dir: &Path, ui: &mut Client, results: &mut Results) {
    ui.fire("launcher.query", json!({"gen": 1, "text": "night light"}))
        .unwrap();
    let shown = results.until(5, |shown| {
        shown["gen"] == 1
            && row(shown, "thing:night").is_some_and(|row| row["title"] == "Turn Night Light Off")
    });
    let rev_before = shown["rev"].as_i64().unwrap();
    fs::write(dir.join("run/mars-nightlight.state"), NIGHT_LIGHT_OFF).unwrap();
    let shown = results.until(5, |shown| {
        row(shown, "thing:night").is_some_and(|row| row["title"] == "Turn Night Light On")
    });
    assert_eq!(
        (shown["gen"].as_i64(), shown["keep"].as_bool()),
        (Some(1), Some(true)),
        "same query, selection kept"
    );
    assert!(shown["rev"].as_i64().unwrap() > rev_before);
    let did = activate(ui, json!({"gen": 1, "row": "thing:night"}));
    assert_eq!(
        did,
        json!({"close": true, "do": {"steps": [{"do": "display.nightlight", "args": {"on": true}}]}})
    );
    let raced = activate(
        ui,
        json!({"gen": 1, "rev": rev_before, "row": "thing:night"}),
    );
    assert_eq!(raced["do"]["steps"][0]["args"], json!({"on": false}));
}

fn a_number_goes_to_what_takes_one(ui: &mut Client, results: &mut Results) {
    ui.fire("launcher.query", json!({"gen": 2, "text": "brightness 40"}))
        .unwrap();
    let shown = results.until(5, |shown| {
        shown["gen"] == 2 && row(shown, "thing:brightness").is_some()
    });
    assert_eq!(
        row(&shown, "thing:brightness").unwrap()["title"],
        "Brightness 50% → 40%"
    );
    let did = activate(ui, json!({"gen": 2, "row": "thing:brightness"}));
    assert_eq!(
        did["do"],
        json!({"steps": [{"do": "display.brightness", "args": {"set": 0.4}}]})
    );
}

fn a_confirm_row_acts_on_the_second_enter(ui: &mut Client, results: &mut Results) {
    let restart = json!({"gen": 3, "row": "thing:session:Restart"});
    ui.fire("launcher.query", json!({"gen": 3, "text": "restart"}))
        .unwrap();
    results.until(5, |shown| {
        shown["gen"] == 3 && row(shown, "thing:session:Restart").is_some()
    });
    assert_eq!(
        activate(ui, restart.clone()),
        json!({"close": false, "armed": true, "title": "Restart now? Enter again to restart"})
    );
    results.until(3, |shown| {
        shown["armed"] == json!(["thing:session:Restart"])
    });
    assert_eq!(
        activate(ui, restart.clone()),
        json!({"close": true, "do": {"steps": [{"do": "session.reboot", "args": {}}]}})
    );
    assert_eq!(activate(ui, restart)["armed"], true);
    ui.fire("launcher.query", json!({"gen": 4, "text": "restart"}))
        .unwrap();
    let shown = results.until(5, |shown| shown["gen"] == 4);
    assert_eq!(shown["armed"], json!([]));
    let again = activate(ui, json!({"gen": 4, "row": "thing:session:Restart"}));
    assert_eq!(again["armed"], true, "armed again, not done");
}

fn things_are_listed(ui: &mut Client) {
    let listed = ui.call("launcher.things", json!({})).unwrap().unwrap();
    let things = listed["things"].as_array().unwrap();
    assert!(
        things
            .iter()
            .any(|thing| thing["key"] == "brightness" && thing["level"] == 50)
    );
}

fn an_observing_core_refuses_enter_but_reads() {
    let (observing, dir) = start_things("things-observe", &["--observe"]);
    let mut ui = observing.client(Role::Ui);
    show_launcher(&mut ui);
    ui.fire("launcher.query", json!({"gen": 1, "text": "night light"}))
        .unwrap();
    let mut results = Results::follow(&observing);
    results.until(5, |shown| {
        shown["gen"] == 1 && row(shown, "thing:night").is_some()
    });
    assert_eq!(
        refused_code(&mut ui, json!({"gen": 1, "row": "thing:night"})),
        "denied"
    );
    assert!(ui.call("launcher.things", json!({})).unwrap().is_ok());
    remove_dir_if_present(&dir);
}

#[test]
fn things_follow_the_modules_and_say_what_enter_does() {
    let (core, dir) = start_things("things", &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    show_launcher(&mut ui);
    night_light_row_follows_its_state(&dir, &mut ui, &mut results);
    a_number_goes_to_what_takes_one(&mut ui, &mut results);
    a_confirm_row_acts_on_the_second_enter(&mut ui, &mut results);
    things_are_listed(&mut ui);
    an_observing_core_refuses_enter_but_reads();
    remove_dir_if_present(&dir);
}

fn programs_run(bin: &Path, program: &str) -> Vec<String> {
    common::calls(bin)
        .into_iter()
        .filter(|call| call.starts_with(program))
        .collect()
}

fn copy_web_and_shell_rows_act(ui: &mut Client, results: &mut Results, bin: &Path) {
    let copies = [
        (1, "2^10", "wl-copy --type text/plain 1024"),
        (2, "#88c0d0", "wl-copy --type text/plain #88c0d0"),
        (3, "black star", "wl-copy --type text/plain ★"),
    ];
    for (generation, text, _) in copies {
        enter_on_first_row(ui, results, generation, text);
    }
    common::eventually(Duration::from_secs(3), || {
        programs_run(bin, "wl-copy").len() == 3
    });
    assert_eq!(
        programs_run(bin, "wl-copy"),
        copies.map(|(_, _, copied)| copied)
    );
    ui.fire("launcher.query", json!({"gen": 4, "text": "#88c0d0"}))
        .unwrap();
    results.until(3, |shown| shown["gen"] == 4);
    activate(ui, json!({"gen": 4, "row": "color", "alt": true}));
    enter_on_first_row(ui, results, 5, "?rust & go");
    enter_on_first_row(ui, results, 6, ":sh ls -la");
    common::eventually(Duration::from_secs(3), || launched(bin).len() == 1);
    assert_eq!(
        launched(bin),
        ["xdg-open https://www.google.com/search?q=rust+%26+go"]
    );
    common::eventually(Duration::from_secs(3), || {
        programs_run(bin, "wl-copy").len() == 4
    });
    assert_eq!(
        programs_run(bin, "wl-copy")[3],
        "wl-copy --type text/plain rgb(136, 192, 208)"
    );
}

fn timers_file(core: &Core) -> Vec<Value> {
    fs::read_to_string(core.dir.join("state/mars/timers.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|saved| saved.as_array().cloned())
        .unwrap_or_default()
}

fn a_timer_is_set_through_systemd(core: &Core, ui: &mut Client, results: &mut Results, bin: &Path) {
    let did = enter_on_first_row(ui, results, 7, "tea 10m");
    assert_eq!(did["do"]["steps"][0]["do"], "launcher.set_timer");
    common::eventually(Duration::from_secs(3), || {
        !programs_run(bin, "systemd-run").is_empty()
    });
    let saved = timers_file(core);
    assert_eq!(
        (
            saved.len(),
            saved[0]["kind"].clone(),
            saved[0]["label"].clone(),
            saved[0]["length"].clone()
        ),
        (1, json!("timer"), json!("Tea"), json!(600.0))
    );
    let id = saved[0]["id"].as_str().unwrap();
    let armed = programs_run(bin, "systemd-run")[0].clone();
    let ctl = Path::new(env!("CARGO_BIN_EXE_mars-core")).with_file_name("mars-core-ctl");
    let expected_start = format!(
        "systemd-run --user --quiet --collect --unit=mars-timer-{id} --description=Timer: Tea --on-calendar="
    );
    assert!(armed.starts_with(&expected_start), "{armed}");
    let expected_end = format!(
        "--timer-property=AccuracySec=1s -- {} --dir {} call launcher.ring {{\"id\":\"{id}\"}}",
        ctl.display(),
        core.dir.display()
    );
    assert!(armed.ends_with(&expected_end), "{armed}");
}

fn rows(core: &Core, topic: &str) -> Vec<Value> {
    snap(&core.socket(), topic).as_array().unwrap().clone()
}

fn one_tea_rings(core: &Core) -> String {
    common::eventually(Duration::from_secs(3), || {
        rows(core, "notify.toasts").len() == 1 && rows(core, "notify.list").len() == 1
    });
    let note = rows(core, "notify.list").remove(0);
    assert_eq!(
        (&note["app"], &note["summary"], &note["critical"]),
        (&json!("Timer"), &json!("Tea"), &json!(true))
    );
    assert_eq!(
        note["actions"],
        json!([["snooze", "Snooze 5 min"], ["stop", "Stop"]])
    );
    let body = note["body"].as_str().unwrap();
    assert!(body.starts_with("10 min timer, set at "), "{body}");
    let kept = timers_file(core);
    assert_eq!((kept.len(), &kept[0]["ringing"]), (1, &json!(true)));
    note["id"].as_str().unwrap().to_string()
}

fn ringing_sounds_and_shows_once_even_in_do_not_disturb(core: &Core, ui: &mut Client, bin: &Path) {
    ui.call("notify.dnd", json!({"on": true})).unwrap().unwrap();
    let id = timers_file(core)[0]["id"].as_str().unwrap().to_string();
    for _ in 0..2 {
        ui.call("launcher.ring", json!({"id": id}))
            .unwrap()
            .unwrap();
        one_tea_rings(core);
    }
    common::eventually(Duration::from_secs(3), || {
        !programs_run(bin, "pw-play").is_empty()
    });
    assert_eq!(
        programs_run(bin, "pw-play")[0],
        "pw-play --media-role Notification --properties { state.restore-props = false mars.system-sound = true } --volume 0.700 /usr/share/sounds/mars-belen/stereo/alarm-clock-elapsed.oga"
    );
}

fn a_restart_rings_it_again_once_and_snooze_sets_it_again(core: &mut Core, bin: &Path) {
    let before = programs_run(bin, "pw-play").len();
    core.restart();
    let mut ui = core.client(Role::Ui);
    let note = one_tea_rings(core);
    common::eventually(Duration::from_secs(3), || {
        programs_run(bin, "pw-play").len() > before
    });
    let id = timers_file(core)[0]["id"].as_str().unwrap().to_string();
    ui.call("launcher.ring", json!({"id": id}))
        .unwrap()
        .unwrap();
    assert_eq!(
        one_tea_rings(core),
        note,
        "the unit and the restart ring it once"
    );
    ui.call("notify.invoke", json!({"id": note, "key": "snooze"}))
        .unwrap()
        .unwrap();
    common::eventually(Duration::from_secs(3), || {
        let kept = timers_file(core);
        kept.len() == 1 && kept[0]["ringing"] == Value::Null
    });
    let again = timers_file(core).remove(0);
    assert_eq!(
        (&again["label"], &again["length"]),
        (&json!("Tea"), &json!(300.0))
    );
    assert!(rows(core, "notify.list").is_empty());
}

fn flashes_while(core: &Core, act: impl FnOnce(&mut Client)) -> usize {
    let mut page = core.client(Role::Ctl);
    page.call("accessibility.set", json!({"flash": true}))
        .unwrap()
        .unwrap();
    let mut screen = core.client(Role::Ui);
    screen.sub(&["accessibility.flash"]).unwrap().unwrap();
    act(&mut page);
    let mut flashes = 0;
    while let Some(message) = screen.recv_timeout(Duration::from_secs(4)).unwrap() {
        flashes += usize::from(matches!(message, Msg::Ev { .. }));
    }
    flashes
}

fn cancelled_and_closed_ones_are_gone(core: &Core, bin: &Path) {
    let mut ui = core.client(Role::Ui);
    let id = timers_file(core)[0]["id"].as_str().unwrap().to_string();
    ui.call("launcher.cancel_timer", json!({"id": id}))
        .unwrap()
        .unwrap();
    assert!(timers_file(core).is_empty());
    common::eventually(Duration::from_secs(3), || {
        programs_run(bin, "systemctl --user stop").len() == 1
    });
    assert_eq!(
        programs_run(bin, "systemctl --user stop")[0],
        format!("systemctl --user stop mars-timer-{id}.timer")
    );
    let call = json!({"kind": "reminder", "label": "call", "due": 1.0, "length": 0.0});
    ui.call("launcher.set_timer", call).unwrap().unwrap();
    let id = timers_file(core)[0]["id"].as_str().unwrap().to_string();
    assert_eq!(
        flashes_while(core, |ui| {
            ui.call("launcher.ring", json!({"id": id}))
                .unwrap()
                .unwrap();
        }),
        1,
        "it sounds once"
    );
    let mut ui = core.client(Role::Ui);
    common::eventually(Duration::from_secs(3), || {
        rows(core, "notify.list").len() == 1
    });
    let note = rows(core, "notify.list").remove(0);
    assert_eq!(note["actions"], json!([["snooze", "Snooze 5 min"]]));
    ui.call("notify.dismiss", json!({"id": note["id"]}))
        .unwrap()
        .unwrap();
    common::eventually(Duration::from_secs(3), || timers_file(core).is_empty());
}

#[test]
fn copy_web_shell_and_timer_rows_act() {
    let (dir, mut variables) = world("rows", "0");
    variables.push(("SHELL".into(), "/bin/sh".into()));
    let bin = dir.join("bin");
    for program in ["xdg-open", "systemd-run", "pw-play"] {
        common::logging_script(&bin, program, "");
    }
    common::wl_copy_logging_its_text(&bin);
    common::logging_script(&bin, "systemctl", "");
    let sounds = dir.join("prefix/share/mars/theme/sounds");
    fs::create_dir_all(&sounds).unwrap();
    fs::write(sounds.join("mars-belen.toml"), MARS_SOUNDS).unwrap();
    variables.push((
        "MARS_PREFIX".into(),
        dir.join("prefix").display().to_string(),
    ));
    let user_manager = FakeUserManager::start();
    variables.push((
        "DBUS_SESSION_BUS_ADDRESS".into(),
        user_manager.address().into(),
    ));
    variables.push(("XDG_CURRENT_DESKTOP".into(), "Hyprland".into()));
    let modules = "launcher,clipboard,spawn,sounds,notify,accessibility";
    let mut core = start_core(modules, &variables, &[]);
    let mut results = Results::follow(&core);
    let mut ui = core.client(Role::Ui);
    copy_web_and_shell_rows_act(&mut ui, &mut results, &bin);
    common::eventually(Duration::from_secs(3), || {
        scoped_apps(&user_manager).len() == 2
    });
    let mut scoped = scoped_apps(&user_manager);
    scoped.sort();
    assert_eq!(scoped, ["sh", "xdg\\x2dopen"]);
    a_timer_is_set_through_systemd(&core, &mut ui, &mut results, &bin);
    ringing_sounds_and_shows_once_even_in_do_not_disturb(&core, &mut ui, &bin);
    a_restart_rings_it_again_once_and_snooze_sets_it_again(&mut core, &bin);
    cancelled_and_closed_ones_are_gone(&core, &bin);

    let forgotten =
        json!([{"id": "abc", "due": 1.0, "kind": "alarm", "label": "", "length": 0, "set": 0}]);
    fs::write(
        core.dir.join("state/mars/timers.json"),
        forgotten.to_string(),
    )
    .unwrap();
    core.restart();
    common::eventually(Duration::from_secs(3), || {
        programs_run(&bin, "systemd-run").len() == 4
    });
    assert!(
        programs_run(&bin, "systemd-run")[3].contains("--unit=mars-timer-abc"),
        "set again at start"
    );
    drop(core);
    remove_dir_if_present(&dir);
}

#[test]
fn a_timer_that_rings_before_there_are_notifications_shows_once_there_are() {
    let (dir, mut variables) = world("late", "0");
    let bus = Bus::start(BusKind::Session);
    variables.push(("DBUS_SESSION_BUS_ADDRESS".into(), bus.address.clone()));
    common::logging_script(&dir.join("bin"), "systemd-run", "exit 1");
    let mut core = start_core("launcher,sounds,notify", &variables, &[]);
    core.stop();
    let rings = json!([{"id": "abc", "due": 1.0, "kind": "alarm", "label": "Tea", "length": 0,
                        "set": 0, "ringing": true}]);
    fs::create_dir_all(core.dir.join("state/mars")).unwrap();
    fs::write(core.dir.join("state/mars/timers.json"), rings.to_string()).unwrap();
    let pictures = core.dir.join("notify");
    remove_dir_if_present(&pictures);
    fs::write(&pictures, "").unwrap();
    core.restart();
    common::eventually(Duration::from_secs(5), || {
        core.log().contains("module notify: ")
            && core
                .log()
                .contains("no notification yet for a timer that rings")
    });
    fs::remove_file(&pictures).unwrap();
    common::eventually(Duration::from_secs(8), || {
        rows(&core, "notify.toasts").len() == 1
    });
    let mut ui = core.client(Role::Ui);
    let note = rows(&core, "notify.list").remove(0);
    assert_eq!(
        (&note["app"], &note["summary"]),
        (&json!("Alarm"), &json!("Tea"))
    );
    let closed = json!({"key": "mars-timer-abc", "answer": null});
    let refused = ui.call("launcher.ring_closed", closed).unwrap();
    assert_eq!(refused.unwrap_err().code, "denied", "only core ends a ring");
    ui.call("notify.invoke", json!({"id": note["id"], "key": "snooze"}))
        .unwrap()
        .unwrap();
    common::eventually(Duration::from_secs(3), || {
        let kept = timers_file(&core);
        kept.len() == 1 && kept[0]["ringing"] == Value::Null
    });
    drop(core);
    remove_dir_if_present(&dir);
}
