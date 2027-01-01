#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::Read;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use common::Core;
use common::eventually;
use common::snap;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use mars_core_proto::topic;
use serde_json::Value;
use serde_json::json;

const KITCHEN_LIST: &str =
    "🐱\t😀=u1f431/u1f431_u1f600 🔥=u1f431/u1f431_u1f525 🦄🦄=bogus\n😀\t🐱=u1f431/u1f431_u1f600\n";
const STICKER_BYTES: &[u8] = b"\x89PNG a cat grinning";
const CAT_GRINNING: &str = "u1f431/u1f431_u1f600";
const CAT_FIRE: &str = "u1f431/u1f431_u1f525";
const FOLLOW_FOR: Duration = Duration::from_secs(5);
const POLL_EVERY: Duration = Duration::from_millis(100);
const EMOJI_LANGUAGE: &str = "und-zsye";
const TEXT_FONT_LANGUAGES: &str = "aa|de|en|fr";
const TEXT_FONT_FILE: &str = "/usr/share/fonts/sans.ttf";

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-core-emoji-{}-{name}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn home_with_data(name: &str) -> PathBuf {
    let home = scratch(name);
    let repo_data =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../mars/.local/share/mars/data");
    let data = home.join("prefix/share/mars/data");
    fs::create_dir_all(&data).unwrap();
    for file in ["emoji.tsv", "kaomoji.tsv"] {
        fs::copy(repo_data.join(file), data.join(file)).unwrap();
    }
    home
}

fn few_emoji_font() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/emoji/few-emoji.ttf")
}

fn family_resolving_to(bin: &Path, languages: &str, file: &Path) {
    let script = format!(
        "#!/bin/sh\n[ \"$*\" = \"--format %{{lang}}\n%{{file}}\n%{{index}} emoji\" ] || exit 1\nprintf '%s\\n%s\\n0' '{languages}' '{}'\n",
        file.display()
    );
    let path = bin.join("fc-match");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn emoji_font_in(bin: &Path, file: &Path) {
    family_resolving_to(bin, EMOJI_LANGUAGE, file);
}

fn no_emoji_font_installed(bin: &Path) {
    family_resolving_to(bin, TEXT_FONT_LANGUAGES, Path::new(TEXT_FONT_FILE));
}

fn table_ids(core: &Core) -> Vec<Value> {
    snap(&core.socket(), "emoji.table")
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].clone())
        .collect()
}

fn query(ui: &mut Client, asked: Value) {
    ui.call("emoji.query", asked).unwrap().unwrap();
}

fn set_shown(ui: &mut Client, surfaces: &[&str]) {
    ui.call("ui.shown", json!({"surfaces": surfaces}))
        .unwrap()
        .unwrap();
}

fn table_row(core: &Core, glyph: &str) -> Value {
    snap(&core.socket(), "emoji.table")
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == glyph)
        .unwrap()
        .clone()
}

fn search_finds_the_cat(core: &Core, ui: &mut Client) {
    let table = snap(&core.socket(), "emoji.table");
    assert!(table.as_array().unwrap().len() > 1900);
    let wave = table_row(core, "👋");
    assert_eq!(wave["glyph"], "👋");
    assert_eq!(wave["tones"].as_array().unwrap().len(), 5);
    query(ui, json!({"gen": 3, "text": "cat face", "tab": "all"}));
    let results = snap(&core.socket(), "emoji.results");
    assert_eq!(
        (
            results["gen"].clone(),
            results["sections"][0]["title"].clone()
        ),
        (json!(3), json!("Search Results"))
    );
    assert_eq!(results["sections"][0]["items"][0], "🐱");
}

fn saved_tone_and_use_are_followed(core: &Core, ui: &mut Client, state: &Path) {
    fs::write(
        state.join("emoji.json"),
        r#"{"uses": {"🔥": [1794700000.0]}, "tones": {"👋": 3}}"#,
    )
    .unwrap();
    eventually(Duration::from_secs(3), || {
        table_row(core, "👋")["glyph"] == "👋🏽"
    });
    query(ui, json!({"gen": 4, "text": "", "tab": "frequent"}));
    let frequent = snap(&core.socket(), "emoji.results")["sections"][0]["items"].clone();
    assert_eq!(frequent, json!(["🔥"]));
    let suggested = ui
        .call("emoji.suggest", json!({"word": "waving"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        suggested["items"][0],
        json!({"id": "👋", "glyph": "👋🏽", "name": "waving hand"}),
        "{suggested}"
    );
}

fn kitchen_is_held_only_while_shown(core: &Core, ui: &mut Client) {
    set_shown(ui, &["emoji"]);
    query(ui, json!({"gen": 5, "text": "", "tab": "kitchen"}));
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "emoji.kitchen")["state"] == "ready"
    });
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "emoji.results")["sections"][0]["items"] == json!(["😀", "🐱"])
    });
    query(
        ui,
        json!({"gen": 6, "text": "", "tab": "kitchen", "base": "🐱"}),
    );
    let mixes = snap(&core.socket(), "emoji.results")["sections"][0]["items"].clone();
    assert_eq!(
        mixes[0],
        json!({"partner": "😀", "path": CAT_GRINNING, "name": "cat face + grinning face"})
    );
    assert_eq!(mixes.as_array().unwrap().len(), 2);
    set_shown(ui, &[]);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "emoji.kitchen")["state"] == "off"
    });
}

#[test]
fn search_tones_suggestions_and_the_kitchen() {
    let home = home_with_data("home");
    let bin = scratch("bin");
    no_emoji_font_installed(&bin);
    let core = observing_core(&home, &bin);
    let state = core.dir.join("state/mars");
    let cache = core.dir.join("cache/mars");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("emoji-kitchen-v2.tsv"), KITCHEN_LIST).unwrap();
    eventually(Duration::from_secs(3), || state.is_dir());

    let mut ui = core.client(Role::Ui);
    search_finds_the_cat(&core, &mut ui);
    saved_tone_and_use_are_followed(&core, &mut ui, &state);
    kitchen_is_held_only_while_shown(&core, &mut ui);
    for verb in ["emoji.use", "emoji.tone", "emoji.type", "emoji.copy"] {
        let refused = ui.call(verb, json!({"glyph": "😀"})).unwrap().unwrap_err();
        assert_eq!(refused.code, "denied", "{verb}");
    }
    drop(core);
    for dir in [home, bin] {
        fs::remove_dir_all(dir).ok();
    }
}

fn observing_core(home: &Path, bin: &Path) -> Core {
    Core::start_with(
        &["--modules", "emoji", "--observe"],
        &[
            ("HOME", home.to_str().unwrap()),
            ("MARS_PREFIX", home.join("prefix").to_str().unwrap()),
            ("PATH", bin.to_str().unwrap()),
        ],
    )
}

#[test]
fn emoji_the_system_emoji_font_cannot_draw_as_one_glyph_are_left_out() {
    let home = home_with_data("home-face");
    let bin = scratch("bin-face");
    emoji_font_in(&bin, &few_emoji_font());
    let core = observing_core(&home, &bin);
    assert_eq!(
        table_ids(&core),
        [
            "\u{1f600}",
            "\u{2764}\u{fe0f}",
            "\u{1f44b}",
            "\u{1f44d}\u{fe0f}",
            "\u{1f415}\u{fe0f}",
            "\u{1f415}\u{200d}\u{1f9ba}",
            "\u{1f426}\u{fe0f}",
            "\u{1f308}",
            "\u{1f525}",
            "\u{1f9ba}",
            "1\u{fe0f}\u{20e3}",
            "\u{1f3f4}",
            "\u{1f3f3}\u{fe0f}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
            "\u{1f1ef}\u{1f1f5}",
        ]
    );
    assert_eq!(table_row(&core, "👋")["tones"], json!([]));
    assert_eq!(
        table_row(&core, "\u{1f44d}\u{fe0f}")["tones"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let mut ui = core.client(Role::Ui);
    query(&mut ui, json!({"gen": 1, "text": "fire", "tab": "all"}));
    let results = snap(&core.socket(), "emoji.results");
    assert_eq!(results["gen"], 1);
    assert_eq!(results["sections"][0]["items"], json!(["\u{1f525}"]));
    drop(core);
    for dir in [home, bin] {
        fs::remove_dir_all(dir).ok();
    }
}

fn every_emoji_is_offered_whole(core: &Core) {
    let offered = table_ids(core);
    assert!(offered.len() > 1900);
    assert!(offered.contains(&json!("\u{1f426}\u{200d}\u{1f525}")));
    assert_eq!(table_row(core, "👋")["tones"].as_array().unwrap().len(), 5);
}

#[test]
fn every_emoji_is_offered_while_what_the_emoji_font_draws_is_unknown() {
    let home = home_with_data("home-unknown-font");
    let bin = scratch("bin-unknown-font");
    let not_a_font = bin.join("not-a-font.ttf");
    fs::write(&not_a_font, "a text file").unwrap();

    no_emoji_font_installed(&bin);
    every_emoji_is_offered_whole(&observing_core(&home, &bin));
    emoji_font_in(&bin, &bin.join("missing.ttf"));
    every_emoji_is_offered_whole(&observing_core(&home, &bin));
    emoji_font_in(&bin, &not_a_font);
    every_emoji_is_offered_whole(&observing_core(&home, &bin));
    fs::remove_file(bin.join("fc-match")).unwrap();
    every_emoji_is_offered_whole(&observing_core(&home, &bin));
    for dir in [home, bin] {
        fs::remove_dir_all(dir).ok();
    }
}

fn fake_hyprland(run: &Path, answers: Arc<Mutex<Value>>) -> Arc<Mutex<Vec<String>>> {
    let dir = run.join("hypr/SIG");
    fs::create_dir_all(&dir).unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let requests = UnixListener::bind(dir.join(".socket.sock")).unwrap();
    let log = Arc::clone(&asked);
    thread::spawn(move || {
        for mut request in requests.incoming().flatten() {
            let mut buffer = [0u8; 256];
            let read = request.read(&mut buffer).unwrap_or(0);
            let question = String::from_utf8_lossy(&buffer[..read]).to_string();
            let what = question
                .strip_prefix("j/")
                .expect("only j/ queries reach Hyprland")
                .to_string();
            let answer = answers.lock().unwrap()[what.as_str()]
                .as_str()
                .unwrap_or("")
                .to_string();
            log.lock().unwrap().push(what);
            request.write_all(answer.as_bytes()).ok();
        }
    });
    asked
}

#[track_caller]
fn follow(client: &mut Client, mirror: &mut Mirror, mut wanted: impl FnMut(&Mirror) -> bool) {
    let give_up_at = Instant::now() + FOLLOW_FOR;
    while !wanted(mirror) {
        assert!(Instant::now() < give_up_at, "not seen in {FOLLOW_FOR:?}");
        if let Some(message) = client.recv_timeout(POLL_EVERY).unwrap() {
            mirror.apply(&message).unwrap();
        }
    }
}

struct Machine {
    home: PathBuf,
    run: PathBuf,
    stickers: PathBuf,
    image_url: String,
    monitors: Value,
    answers: Arc<Mutex<Value>>,
    asked: Arc<Mutex<Vec<String>>>,
}

fn fake_sticker_server(stickers: &Path) {
    let script = format!(
        "#!/bin/sh\nfor last; do :; done\nwhile [ $# -gt 0 ]; do [ \"$1\" = -o ] && out=\"$2\"; shift; done\ncp \"{}/${{last#https://stickers.test/}}\" \"$out\" && printf 200\n",
        stickers.display()
    );
    let path = stickers.join("curl");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

impl Machine {
    fn new(name: &str) -> Machine {
        let home = home_with_data(&format!("home-{name}"));
        let run = scratch(&format!("run-{name}"));
        let stickers = scratch(&format!("stickers-{name}"));
        fs::create_dir_all(stickers.join("u1f431")).unwrap();
        fs::write(stickers.join(format!("{CAT_GRINNING}.png")), STICKER_BYTES).unwrap();
        let monitors = json!([{"name": "DP-1", "x": -1920, "y": 0, "width": 1920, "height": 1080, "scale": 1, "focused": false},
                              {"name": "eDP-1", "x": 0, "y": 0, "width": 2880, "height": 1800, "scale": 1.6, "focused": true}]);
        let answers = Arc::new(Mutex::new(json!({
            "monitors": monitors.to_string(),
            "marscaret": r#"{"active": true, "x": 600, "y": 300, "w": 2, "h": 20}"#,
            "activewindow": r#"{"at": [100, 100], "size": [800, 600]}"#,
            "cursorpos": r#"{"x": 300, "y": 400}"#,
        })));
        let asked = fake_hyprland(&run, Arc::clone(&answers));
        let image_url = "https://stickers.test/{}.png".to_string();
        fake_sticker_server(&stickers);
        no_emoji_font_installed(&stickers);
        Machine {
            home,
            run,
            stickers,
            image_url,
            monitors,
            answers,
            asked,
        }
    }

    fn core(&self, args: &[&str]) -> Core {
        Core::start_with(
            args,
            &[
                ("HOME", self.home.to_str().unwrap()),
                ("MARS_PREFIX", self.home.join("prefix").to_str().unwrap()),
                ("XDG_RUNTIME_DIR", self.run.to_str().unwrap()),
                ("HYPRLAND_INSTANCE_SIGNATURE", "SIG"),
                ("MARS_CORE_KITCHEN_IMG", self.image_url.as_str()),
                ("PATH", self.path_with_sticker_server().as_str()),
            ],
        )
    }

    fn path_with_sticker_server(&self) -> String {
        format!(
            "{}:{}",
            self.stickers.display(),
            env::var("PATH").unwrap_or_default()
        )
    }

    fn answer(&self, what: &str, answer: Value) {
        self.answers.lock().unwrap()[what] = answer;
    }

    fn remove(self) {
        for dir in [self.home, self.run, self.stickers] {
            fs::remove_dir_all(dir).ok();
        }
    }
}

fn mix_flag(core: &Core, glyph: &str) -> Value {
    table_row(core, glyph)["mix"].clone()
}

fn mix_flags_follow_the_kitchen_list(core: &Core) {
    let cache = core.dir.join("cache/mars");
    eventually(Duration::from_secs(3), || {
        !snap(&core.socket(), "emoji.table")
            .as_array()
            .unwrap()
            .is_empty()
    });
    eventually(Duration::from_secs(3), || mix_flag(core, "🔥") == true);
    fs::write(cache.join("emoji-kitchen-v2.tmp"), KITCHEN_LIST).unwrap();
    fs::rename(
        cache.join("emoji-kitchen-v2.tmp"),
        cache.join("emoji-kitchen-v2.tsv"),
    )
    .unwrap();
    eventually(Duration::from_secs(3), || mix_flag(core, "🔥") == false);
    assert_eq!(
        (
            mix_flag(core, "🐱"),
            mix_flag(core, "😀"),
            mix_flag(core, "🐶")
        ),
        (json!(true), json!(true), json!(false))
    );
}

fn stickers_download_once_into_the_cache(core: &Core, ui: &mut Client) {
    set_shown(ui, &["emoji"]);
    let cat = topic::join("emoji.mixes", &["🐱"]);
    let mut follower = core.client(Role::Ctl);
    follower.sub(&[cat.as_str()]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    follow(&mut follower, &mut mirror, |mirror| mirror.ready(&cat));
    assert_eq!(
        mirror.get(&cat).unwrap().clone(),
        json!([
            {"id": CAT_GRINNING, "partner": "😀", "name": "cat face + grinning face"},
            {"id": CAT_FIRE, "partner": "🔥", "name": "cat face + fire"},
        ])
    );
    let cache = core.dir.join("cache/mars/emoji-kitchen");
    let got = ui
        .call("emoji.sticker", json!({"id": CAT_GRINNING}))
        .unwrap()
        .unwrap();
    let file = cache.join("u1f431_u1f431_u1f600.png");
    assert_eq!(got, json!({"path": file.to_str().unwrap()}));
    assert_eq!(fs::read(&file).unwrap(), STICKER_BYTES);
    follow(&mut follower, &mut mirror, |mirror| {
        mirror.get(&cat).unwrap()[0]["path"] == file.to_str().unwrap()
    });
    let again = ui
        .call("emoji.sticker", json!({"id": CAT_GRINNING}))
        .unwrap()
        .unwrap();
    assert_eq!(again, got);
    let missing = ui
        .call("emoji.sticker", json!({"id": CAT_FIRE}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (missing.code.as_str(), missing.msg.as_str()),
        ("failed", "couldn't download it")
    );
    let left: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(left, ["u1f431_u1f431_u1f600.png"], "no .tmp left behind");
    let outside = ui
        .call("emoji.sticker", json!({"id": "../../etc/passwd"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(outside.code, "not_found");
    for glyph in ["🐶", "cat"] {
        let none = topic::join("emoji.mixes", &[glyph]);
        follower.sub(&[none.as_str()]).unwrap().unwrap();
        follow(&mut follower, &mut mirror, |mirror| mirror.ready(&none));
        assert_eq!(mirror.get(&none).unwrap(), &json!([]));
    }
}

fn place(ui: &mut Client) -> Value {
    ui.call("emoji.place", json!({"width": 384, "height": 431}))
        .unwrap()
        .unwrap()
}

fn picker_opens_under_caret_then_pointer_then_corner(machine: &Machine, ui: &mut Client) {
    machine.asked.lock().unwrap().clear();
    assert_eq!(
        place(ui),
        json!({"monitor": "eDP-1", "x": 576, "y": 328, "origin": [24, 0]})
    );
    assert_eq!(
        *machine.asked.lock().unwrap(),
        ["monitors", "marscaret", "activewindow"],
        "no pointer asked with a caret"
    );
    machine.answer("marscaret", json!("unknown request"));
    assert_eq!(
        place(ui),
        json!({"monitor": "eDP-1", "x": 276, "y": 408, "origin": [24, 0]})
    );
    for what in ["monitors", "activewindow", "cursorpos"] {
        machine.answer(what, json!(""));
    }
    assert_eq!(
        place(ui),
        json!({"monitor": null, "x": 10, "y": 10, "origin": [192, 0]})
    );
    let refused = ui
        .call("emoji.place", json!({"width": "wide"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
}

fn observe_mode_places_but_downloads_nothing(machine: &Machine) {
    let core = machine.core(&["--modules", "emoji", "--observe"]);
    *machine.answers.lock().unwrap() = json!({"monitors": machine.monitors.to_string(), "marscaret": r#"{"active": false}"#,
                                              "activewindow": "{}", "cursorpos": r#"{"x": -1000, "y": 500}"#});
    let mut ui = core.client(Role::Ui);
    assert_eq!(
        place(&mut ui),
        json!({"monitor": "DP-1", "x": 896, "y": 508, "origin": [24, 0]})
    );
    let refused = ui
        .call("emoji.sticker", json!({"id": CAT_GRINNING}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "denied");
    assert!(
        !core.dir.join("cache/mars/emoji-kitchen").exists(),
        "nothing downloaded"
    );
}

#[test]
fn the_mix_flag_stickers_and_where_the_picker_opens() {
    let machine = Machine::new("place");
    let core = machine.core(&["--modules", "emoji"]);
    mix_flags_follow_the_kitchen_list(&core);
    let mut ui = core.client(Role::Ui);
    stickers_download_once_into_the_cache(&core, &mut ui);
    picker_opens_under_caret_then_pointer_then_corner(&machine, &mut ui);
    drop(core);
    observe_mode_places_but_downloads_nothing(&machine);
    machine.remove();
}

fn fake_caret(run: &Path, answer: &'static [u8]) -> Arc<Mutex<Vec<String>>> {
    let listener = UnixListener::bind(run.join("mars-caret.sock")).unwrap();
    let committed = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&committed);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            seen.lock().unwrap().push(text);
            stream.write_all(answer).unwrap();
        }
    });
    committed
}

fn typed_through_the_caret_else_wtype(ui: &mut Client, run: &Path, bin: &Path) {
    let committed = fake_caret(run, b"ok");
    ui.call("emoji.type", json!({"text": "🐱😀"}))
        .unwrap()
        .unwrap();
    assert_eq!(*committed.lock().unwrap(), ["🐱😀"]);
    assert!(common::calls(bin).is_empty());
    fs::remove_file(run.join("mars-caret.sock")).unwrap();
    let asked = Instant::now();
    ui.call("emoji.type", json!({"text": "🔥"}))
        .unwrap()
        .unwrap();
    assert!(asked.elapsed() >= Duration::from_millis(110));
    ui.call("emoji.copy", json!({"text": "🦄"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        common::calls(bin),
        ["wtype -- 🔥", "wl-copy --type text/plain 🦄"]
    );
}

fn a_use_is_counted_and_saved(core: &Core, ui: &mut Client) {
    ui.call("emoji.use", json!({"glyph": "🐱"}))
        .unwrap()
        .unwrap();
    let file = core.dir.join("state/mars/emoji.json");
    eventually(Duration::from_secs(3), || {
        fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|saved| saved["uses"]["🐱"].as_array().is_some_and(|u| u.len() == 1))
    });
    query(ui, json!({"gen": 1, "text": "", "tab": "frequent"}));
    let frequent = snap(&core.socket(), "emoji.results")["sections"][0]["items"].clone();
    assert_eq!(frequent, json!(["🐱"]));
    let unknown = ui.call("emoji.use", json!({"glyph": "x"})).unwrap();
    assert_eq!(unknown.unwrap_err().code, "not_found");
}

fn a_tone_and_uses_in_quick_succession_are_all_saved(core: &Core, ui: &mut Client) {
    const USES: usize = 12;
    ui.call("emoji.tone", json!({"glyph": "👋", "tone": 3}))
        .unwrap()
        .unwrap();
    for _ in 0..USES {
        ui.call("emoji.use", json!({"glyph": "👋"}))
            .unwrap()
            .unwrap();
    }
    let text = fs::read_to_string(core.dir.join("state/mars/emoji.json")).unwrap();
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["uses"]["👋"].as_array().unwrap().len(), USES);
    assert_eq!(saved["tones"]["👋"], 3);
}

#[test]
fn chosen_emoji_are_typed_copied_and_counted() {
    let home = home_with_data("home-act");
    let run = scratch("run-act");
    let bin = scratch("bin-act");
    common::logging_script(&bin, "wtype", "");
    common::wl_copy_logging_its_text(&bin);
    no_emoji_font_installed(&bin);
    let core = Core::start_with(
        &["--modules", "emoji"],
        &[
            ("HOME", home.to_str().unwrap()),
            ("MARS_PREFIX", home.join("prefix").to_str().unwrap()),
            ("XDG_RUNTIME_DIR", run.to_str().unwrap()),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    let mut ui = core.client(Role::Ui);
    typed_through_the_caret_else_wtype(&mut ui, &run, &bin);
    a_use_is_counted_and_saved(&core, &mut ui);
    a_tone_and_uses_in_quick_succession_are_all_saved(&core, &mut ui);
    drop(core);
    for dir in [home, run, bin] {
        fs::remove_dir_all(dir).ok();
    }
}

fn a_tone_is_kept_and_shown(core: &Core, ui: &mut Client) {
    ui.call("emoji.tone", json!({"glyph": "👋", "tone": 3}))
        .unwrap()
        .unwrap();
    assert_eq!(table_row(core, "👋")["glyph"], "👋🏽");
    let file = core.dir.join("state/mars/emoji.json");
    let saved_tone = || {
        fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(|saved| saved["tones"]["👋"].clone())
    };
    eventually(Duration::from_secs(3), || saved_tone() == Some(json!(3)));
    ui.call("emoji.tone", json!({"glyph": "👋", "tone": 0}))
        .unwrap()
        .unwrap();
    assert_eq!(table_row(core, "👋")["glyph"], "👋");
    eventually(Duration::from_secs(3), || saved_tone() == Some(Value::Null));
    for (args, code) in [
        (json!({"glyph": "👋", "tone": 6}), "bad_request"),
        (json!({"glyph": "x", "tone": 1}), "not_found"),
    ] {
        assert_eq!(ui.call("emoji.tone", args).unwrap().unwrap_err().code, code);
    }
}

fn a_sticker_is_copied_as_a_picture_and_pasted(core: &Core, ui: &mut Client, bin: &Path) {
    set_shown(ui, &["emoji"]);
    let cat = topic::join("emoji.mixes", &["🐱"]);
    let mut follower = core.client(Role::Ctl);
    follower.sub(&[cat.as_str()]).unwrap().unwrap();
    let mut mirror = Mirror::new();
    follow(&mut follower, &mut mirror, |mirror| {
        mirror.get(&cat).is_some_and(|rows| rows != &json!([]))
    });
    drop(follower);
    set_shown(ui, &[]);
    let asked = Instant::now();
    ui.call("emoji.paste_sticker", json!({"id": CAT_GRINNING}))
        .unwrap()
        .unwrap();
    assert!(asked.elapsed() >= Duration::from_millis(110));
    ui.call(
        "emoji.paste_sticker",
        json!({"id": CAT_GRINNING, "copy": true}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        common::calls(bin),
        [
            "wl-copy --type image/png",
            "wtype -M ctrl -k v -m ctrl",
            "wl-copy --type image/png"
        ]
    );
    assert_eq!(fs::read(bin.join("copied")).unwrap(), STICKER_BYTES);
    let missing = ui
        .call("emoji.paste_sticker", json!({"id": CAT_FIRE}))
        .unwrap()
        .unwrap_err();
    assert_eq!(missing.msg, "couldn't download it");
    let unlisted = ui
        .call("emoji.paste_sticker", json!({"id": "u1/x"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(unlisted.code, "not_found");
}

#[test]
fn tones_are_kept_and_stickers_pasted() {
    let machine = Machine::new("paste");
    let bin = scratch("bin-sticker");
    common::logging_script(
        &bin,
        "wl-copy",
        &format!("cat > {}\n", bin.join("copied").display()),
    );
    common::logging_script(&bin, "wtype", "");
    let path = format!("{}:{}:/usr/bin", bin.display(), machine.stickers.display());
    let core = Core::start_with(
        &["--modules", "emoji"],
        &[
            ("HOME", machine.home.to_str().unwrap()),
            ("MARS_PREFIX", machine.home.join("prefix").to_str().unwrap()),
            ("XDG_RUNTIME_DIR", machine.run.to_str().unwrap()),
            ("MARS_CORE_KITCHEN_IMG", machine.image_url.as_str()),
            ("PATH", path.as_str()),
        ],
    );
    let cache = core.dir.join("cache/mars");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("emoji-kitchen-v2.tsv"), KITCHEN_LIST).unwrap();
    let mut ui = core.client(Role::Ui);
    eventually(Duration::from_secs(3), || {
        !snap(&core.socket(), "emoji.table")
            .as_array()
            .unwrap()
            .is_empty()
    });
    a_tone_is_kept_and_shown(&core, &mut ui);
    a_sticker_is_copied_as_a_picture_and_pasted(&core, &mut ui, &bin);
    drop(core);
    machine.remove();
    fs::remove_dir_all(bin).ok();
}

#[test]
fn a_missing_kitchen_list_is_fetched_once_as_the_kitchen_opens() {
    let machine = Machine::new("fetch");
    let bin = scratch("bin-fetch");
    fs::write(bin.join("list.tsv"), KITCHEN_LIST).unwrap();
    common::logging_script(
        &bin,
        "mars-emoji-data",
        &format!(
            "sleep 0.3\nmkdir -p \"$XDG_CACHE_HOME/mars\"\ncp {} \"$XDG_CACHE_HOME/mars/emoji-kitchen-v2.tsv\"\n",
            bin.join("list.tsv").display()
        ),
    );
    no_emoji_font_installed(&bin);
    let path = format!("{}:/usr/bin", bin.display());
    let core = Core::start_with(
        &["--modules", "emoji"],
        &[
            ("HOME", machine.home.to_str().unwrap()),
            ("MARS_PREFIX", machine.home.join("prefix").to_str().unwrap()),
            ("XDG_RUNTIME_DIR", machine.run.to_str().unwrap()),
            ("PATH", path.as_str()),
        ],
    );
    let mut ui = core.client(Role::Ui);
    set_shown(&mut ui, &["emoji"]);
    query(&mut ui, json!({"gen": 1, "text": "", "tab": "kitchen"}));
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "emoji.kitchen")["msg"]
            == "Getting the Emoji Kitchen list…\n(one time, ~100MB download)"
    });
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "emoji.kitchen")["state"] == "ready"
    });
    assert_eq!(common::calls(&bin), ["mars-emoji-data --update-kitchen"]);
    drop(core);
    fs::remove_dir_all(&bin).ok();
    machine.remove();
}
