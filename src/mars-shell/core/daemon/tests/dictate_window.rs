#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{
    Core, LONG_WAIT, TempFolder, calls, eventually, logging_script, snap, wl_copy_logging_its_text,
};
use mars_core_proto::Role;
use serde_json::{Value, json};

static NEXT_WINDOW: AtomicU32 = AtomicU32::new(0);

fn scratch() -> TempFolder {
    let number = NEXT_WINDOW.fetch_add(1, Ordering::Relaxed);
    TempFolder::new(&format!("dictwin-{number}"))
}

fn since_epoch() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap()
}

fn seconds_ago(seconds: f64) -> f64 {
    ((since_epoch().as_secs_f64() - seconds) * 1000.0).round() / 1000.0
}

fn zone_where_it_is_midday() -> String {
    let utc_hour = i64::try_from(since_epoch().as_secs() / 3600 % 24).unwrap();
    format!("Etc/GMT{:+}", utc_hour - 12)
}

fn history_line(t: f64, text: &str, app: &str) -> String {
    format!("{}\n", json!({"t": t, "text": text, "app": app}))
}

fn ids(topic: &Value) -> Vec<String> {
    topic
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect()
}

struct Window {
    core: Core,
    data: PathBuf,
    cache: PathBuf,
    bin: PathBuf,
    _root: TempFolder,
}

impl Window {
    fn start(allowing: bool) -> Window {
        Window::start_with(allowing, &[])
    }

    fn start_with(allowing: bool, more_env: &[(&str, &str)]) -> Window {
        let root = scratch();
        let data = root.join("data");
        let config = root.join("config");
        let run = root.join("run");
        fs::create_dir_all(&run).unwrap();
        fs::create_dir_all(data.join("mars-dictate")).unwrap();
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        wl_copy_logging_its_text(&bin);
        logging_script(
            &bin,
            "mars-dictate",
            "/usr/bin/rm -f \"$XDG_DATA_HOME/mars-dictate/cleanup-off\"",
        );
        let mut args = vec!["--modules", "dictate"];
        if !allowing {
            args.extend(["--profile", "dev"]);
        }
        let mut env = vec![
            ("XDG_DATA_HOME", data.to_str().unwrap()),
            ("XDG_CONFIG_HOME", config.to_str().unwrap()),
            ("XDG_RUNTIME_DIR", run.to_str().unwrap()),
            ("PATH", bin.to_str().unwrap()),
        ];
        env.extend_from_slice(more_env);
        let core = Core::start_with(&args, &env);
        let cache = core.dir.join("cache").join("mars-dictate");
        Window {
            core,
            data: data.join("mars-dictate"),
            cache,
            bin,
            _root: root,
        }
    }

    fn topic(&self, name: &str) -> Value {
        snap(&self.core.socket(), name)
    }

    fn call(&self, verb: &str, args: Value) -> Result<Value, String> {
        let mut ui = self.core.client(Role::Ui);
        ui.call(verb, args)
            .unwrap()
            .map_err(|error| format!("{}: {}", error.code, error.msg))
    }
}

#[test]
fn an_empty_data_dir_gives_empty_lists_and_the_defaults() {
    let window = Window::start(true);
    for list in ["dictate.history", "dictate.words", "dictate.snippets"] {
        assert_eq!(window.topic(list), json!([]), "{list}");
    }
    assert_eq!(
        window.topic("dictate.settings"),
        json!({"live": true, "hands_free": true, "cleanup": true, "learn": true, "pill": true,
               "history": true, "unload_after": 30, "lower": "speakers"})
    );
}

#[test]
fn history_shows_the_last_week_newest_first_and_follows_the_file() {
    let window = Window::start_with(true, &[("TZ", &zone_where_it_is_midday())]);
    let file = window.data.join("history.jsonl");
    let old = seconds_ago(8.0 * 86400.0);
    let first = seconds_ago(300.0);
    let second = seconds_ago(60.0);
    fs::write(
        &file,
        format!(
            "{}not json\n{}{}",
            history_line(old, "too old", ""),
            history_line(first, "first words", "no-such-app"),
            history_line(second, "second\nline", "")
        ),
    )
    .unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.history").as_array().unwrap().len() == 2
    });
    let rows = window.topic("dictate.history");
    assert_eq!(rows[0]["text"], "second\nline");
    assert_eq!(rows[0]["t"], second);
    assert_eq!(rows[0]["day"], "Today");
    assert_eq!(rows[0]["icons"], json!([]));
    assert_eq!(rows[1]["text"], "first words");
    assert_eq!(rows[1]["app"], "no-such-app");
    assert!(
        rows[1]["sub"].as_str().unwrap().ends_with(" · no-such-app"),
        "{rows}"
    );
    assert_eq!(ids(&rows).len(), 2);
}

#[test]
fn forgetting_one_dictation_and_clearing_rewrite_the_file_privately() {
    let window = Window::start(true);
    let file = window.data.join("history.jsonl");
    let keep = seconds_ago(120.0);
    let drop = seconds_ago(90.0);
    fs::write(
        &file,
        format!(
            "{}{}",
            history_line(keep, "keep me", "a"),
            history_line(drop, "drop me", "b")
        ),
    )
    .unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.history").as_array().unwrap().len() == 2
    });
    window.call("dictate.forget", json!({"t": drop})).unwrap();
    let rows = window.topic("dictate.history");
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["text"], "keep me");
    let written = fs::read_to_string(&file).unwrap();
    assert_eq!(written.lines().count(), 1);
    assert!(!written.contains("drop me"));
    let mode = std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
    window.call("dictate.history_clear", json!({})).unwrap();
    assert_eq!(window.topic("dictate.history"), json!([]));
    assert_eq!(fs::read_to_string(&file).unwrap(), "");
}

#[test]
fn words_are_listed_by_what_is_meant_and_kept_in_the_file_as_python_does() {
    let window = Window::start(true);
    let file = window.data.join("words.tsv");
    fs::write(&file, "# mine\njudie\tJudy\nBob \tbob\n").unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.words").as_array().unwrap().len() == 2
    });
    assert_eq!(
        window.topic("dictate.words"),
        json!([{"id": "bob", "meant": "bob"}, {"id": "judie", "meant": "Judy"}])
    );
    window
        .call(
            "dictate.word_add",
            json!({"heard": " Ana ", "meant": " Anna "}),
        )
        .unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# mine\nBob\tbob\nana\tAnna\njudie\tJudy\n"
    );
    assert_eq!(ids(&window.topic("dictate.words")), ["ana", "bob", "judie"]);
    assert_eq!(
        window.call("dictate.word_remove", json!({"heard": "JUDIE"})),
        Ok(json!({"removed": true}))
    );
    assert_eq!(
        window.call("dictate.word_remove", json!({"heard": "judie"})),
        Ok(json!({"removed": false}))
    );
    assert_eq!(ids(&window.topic("dictate.words")), ["ana", "bob"]);
    let refused = window
        .call("dictate.word_add", json!({"heard": "a\tb", "meant": "c"}))
        .unwrap_err();
    assert!(refused.starts_with("bad_request"), "{refused}");
}

#[test]
fn a_word_heard_with_a_hash_is_listed_and_can_be_removed() {
    let window = Window::start(true);
    window
        .call(
            "dictate.word_add",
            json!({"heard": "# #Judie", "meant": "Judy"}),
        )
        .unwrap();
    assert_eq!(
        window.topic("dictate.words"),
        json!([{"id": "judie", "meant": "Judy"}])
    );
    assert_eq!(
        window.call("dictate.word_remove", json!({"heard": "judie"})),
        Ok(json!({"removed": true}))
    );
    let refused = window
        .call("dictate.word_add", json!({"heard": "#", "meant": "hash"}))
        .unwrap_err();
    assert!(refused.starts_with("bad_request"), "{refused}");
}

#[test]
fn snippets_use_the_phrase_as_words_and_store_line_breaks_escaped() {
    let window = Window::start(true);
    let file = window.data.join("snippets.tsv");
    window
        .call(
            "dictate.snippet_add",
            json!({"phrase": "My  Email!", "text": "a@b.c\nsecond"}),
        )
        .unwrap();
    let written = fs::read_to_string(&file).unwrap();
    assert!(written.starts_with("# mars-dictate snippets"), "{written}");
    assert!(written.ends_with("my email\ta@b.c\\nsecond\n"), "{written}");
    assert_eq!(
        window.topic("dictate.snippets"),
        json!([{"id": "my email", "text": "a@b.c\nsecond"}])
    );
    fs::write(&file, "Hello There\tHi\\nyou\n").unwrap();
    eventually(LONG_WAIT, || {
        ids(&window.topic("dictate.snippets")) == ["hello there"]
    });
    assert_eq!(
        window.call("dictate.snippet_remove", json!({"phrase": "hello, THERE"})),
        Ok(json!({"removed": true}))
    );
    assert_eq!(window.topic("dictate.snippets"), json!([]));
}

#[test]
fn a_setting_is_written_with_unknown_keys_kept_and_checked_against_its_kind() {
    let window = Window::start(true);
    let file = window.data.join("settings.json");
    fs::write(
        &file,
        r#"{"live": false, "future": [1, 2], "unload_after": "x"}"#,
    )
    .unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.settings")["live"] == false
    });
    assert_eq!(window.topic("dictate.settings")["unload_after"], 30);
    window
        .call(
            "dictate.setting",
            json!({"key": "lower", "value": "always"}),
        )
        .unwrap();
    window
        .call(
            "dictate.setting",
            json!({"key": "unload_after", "value": 5.0}),
        )
        .unwrap();
    let written: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(written["future"], json!([1, 2]));
    assert_eq!(written["live"], false);
    assert_eq!(written["lower"], "always");
    assert_eq!(written["unload_after"], 5);
    let settings = window.topic("dictate.settings");
    assert_eq!(settings["lower"], "always");
    assert!(settings.get("future").is_none());
    for bad in [
        json!({"key": "live", "value": "yes"}),
        json!({"key": "nope", "value": true}),
        json!({"key": "live"}),
    ] {
        let refused = window.call("dictate.setting", bad).unwrap_err();
        assert!(refused.starts_with("bad_request"), "{refused}");
    }
}

#[test]
fn copy_runs_wl_copy_with_the_text() {
    let window = Window::start(true);
    window
        .call("dictate.copy", json!({"text": "hello there"}))
        .unwrap();
    assert_eq!(
        calls(&window.bin),
        ["wl-copy --type text/plain hello there"]
    );
}

#[test]
fn an_observing_core_lists_but_changes_nothing() {
    let window = Window::start(false);
    fs::write(window.data.join("words.tsv"), "judie\tJudy\n").unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.words").as_array().unwrap().len() == 1
    });
    let calls_made = [
        ("dictate.setting", json!({"key": "live", "value": false})),
        ("dictate.word_add", json!({"heard": "a", "meant": "b"})),
        ("dictate.word_remove", json!({"heard": "judie"})),
        ("dictate.snippet_add", json!({"phrase": "a", "text": "b"})),
        ("dictate.snippet_remove", json!({"phrase": "a"})),
        ("dictate.forget", json!({"t": 1.0})),
        ("dictate.history_clear", json!({})),
        ("dictate.copy", json!({"text": "x"})),
        ("dictate.turn_off", json!({})),
        ("dictate.retest", json!({})),
        ("dictate.set_up_gpu", json!({})),
    ];
    for (verb, args) in calls_made {
        let refused = window.call(verb, args).unwrap_err();
        assert!(refused.starts_with("denied"), "{verb}: {refused}");
    }
    assert_eq!(
        fs::read_to_string(window.data.join("words.tsv")).unwrap(),
        "judie\tJudy\n"
    );
    assert!(!window.data.join("settings.json").exists());
}

#[test]
fn setting_up_shows_the_install_and_ready_once_it_is() {
    let window = Window::start(true);
    fs::create_dir_all(&window.cache).unwrap();
    let progress = window.cache.join("install.json");
    fs::write(
        &progress,
        r#"{"phase": "download", "done": 250, "total": 1000, "message": ""}"#,
    )
    .unwrap();
    window.call("dictate.switched", json!({})).unwrap();
    assert_eq!(
        window.topic("dictate.setup"),
        json!({"state": "installing", "share": 0.25})
    );
    let mut follower = window.core.client(Role::Ctl);
    follower.sub(&["dictate.setup"]).unwrap().unwrap();
    fs::write(
        &progress,
        r#"{"phase": "failed", "done": 0, "total": 0, "message": "No network."}"#,
    )
    .unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.setup")["state"] == "failed"
    });
    assert_eq!(window.topic("dictate.setup")["message"], "No network.");
    fs::write(window.data.join("ready"), "").unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.setup")["state"] == "ready"
    });
    fs::write(
        window.data.join("cleanup-off"),
        "too slow on this machine (about 17 s a correction)",
    )
    .unwrap();
    eventually(LONG_WAIT, || {
        window.topic("dictate.setup")["cleanup_off"]
            == "too slow on this machine (about 17 s a correction)"
    });
    window.call("dictate.retest", json!({})).unwrap();
    assert!(calls(&window.bin).contains(&"mars-dictate retest".to_owned()));
    eventually(LONG_WAIT, || {
        window.topic("dictate.setup")["cleanup_off"].is_null()
    });
}

struct GpuMachine {
    window: Window,
    packages: PathBuf,
    _system: TempFolder,
}

impl GpuMachine {
    fn start(allowing: bool) -> GpuMachine {
        let system = scratch();
        let card = system.join("sys/class/drm/card0/device");
        fs::create_dir_all(&card).unwrap();
        fs::write(card.join("vendor"), "0x8086\n").unwrap();
        fs::write(card.join("device"), "0x7d55\n").unwrap();
        let packages = system.join("var/lib/pacman/local");
        fs::create_dir_all(&packages).unwrap();
        let window = Window::start_with(allowing, &[("MARS_SYSROOT", system.to_str().unwrap())]);
        fs::write(window.data.join("ready"), "").unwrap();
        GpuMachine {
            window,
            packages,
            _system: system,
        }
    }

    fn gpu_support(&self) -> Value {
        self.window.topic("dictate.setup")["gpu_support"].clone()
    }

    fn install_runtime(&self) {
        fs::create_dir_all(self.packages.join("intel-compute-runtime-26.40.40196.8-1")).unwrap();
        fs::create_dir_all(self.packages.join("ocl-icd-2.3.3-1")).unwrap();
    }
}

#[test]
fn gpu_support_is_read_again_when_packages_change() {
    let machine = GpuMachine::start(false);
    let mut follower = machine.window.core.client(Role::Ctl);
    follower.sub(&["dictate.setup"]).unwrap().unwrap();
    eventually(LONG_WAIT, || machine.gpu_support()["state"] == "missing");
    machine.install_runtime();
    eventually(LONG_WAIT, || machine.gpu_support().is_null());
    assert_eq!(machine.window.topic("dictate.setup")["state"], "ready");
}

#[test]
fn an_arrived_runtime_whose_install_run_fails_offers_to_try_again() {
    let machine = GpuMachine::start(true);
    let mut follower = machine.window.core.client(Role::Ctl);
    follower.sub(&["dictate.setup"]).unwrap().unwrap();
    eventually(LONG_WAIT, || machine.gpu_support()["state"] == "missing");
    let refused = machine
        .window
        .call("dictate.set_up_gpu", json!({}))
        .unwrap_err();
    assert!(refused.starts_with("unavailable"), "{refused}");
    machine.install_runtime();
    eventually(LONG_WAIT, || machine.gpu_support()["state"] == "failed");
    assert_eq!(
        machine
            .window
            .call("dictate.set_up_gpu", json!({}))
            .unwrap(),
        json!({})
    );
}
