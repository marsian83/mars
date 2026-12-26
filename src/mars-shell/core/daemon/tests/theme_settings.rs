#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;
#[path = "theme_settings/profiles.rs"]
mod profiles;

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::{Core, LONG_WAIT, SHORT_WAIT, calls, eventually, logging_script, snap, until};
use mars_core_proto::client::Client;
use mars_core_proto::{FromCore, Role};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

const MARS: &str = r##"name = "Mars"
tags = ["cool"]
wallpapers = ["linuxdotexe/nordic-wallpapers"]

[syntax]
keyword = "#81A1C1"

[colors]
bg         = "#2E3440"
bg_alt     = "#3B4252"
surface    = "#434C5E"
overlay    = "#4C566A"
fg         = "#D8DEE9"
fg_alt     = "#E5E9F0"
fg_bright  = "#ECEFF4"
teal       = "#8FBCBB"
accent     = "#88C0D0"
accent_alt = "#81A1C1"
accent_dim = "#5E81AC"
comment    = "#7184AA"
red        = "#BF616A"
orange     = "#D08770"
yellow     = "#EBCB8B"
green      = "#A3BE8C"
purple     = "#B48EAD"
"##;
const BASE: &str = include_str!("../../../../../theme/base.toml");
const COLORS_TEMPLATE: &str = include_str!("../../../../../theme/templates/colors.css");
const REAL_REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../..");
const SLOW_MARS_THEME: &str = r#"scheme=$(sed -n 's/^scheme = "\(.*\)"/\1/p' "$HOME/.config/mars/settings.toml")
bg=$(sed -n 's/^bg *= "\(.*\)"/\1/p' "$MARS_PREFIX/share/mars/theme/schemes/$scheme.toml")
sleep 0.3
printf '@define-color bg %s;\n' "$bg" > "$HOME/.config/mars/theme/colors.css.new"
mv "$HOME/.config/mars/theme/colors.css.new" "$HOME/.config/mars/theme/colors.css""#;
const RECORDING_MARS_THEME: &str =
    r#"sed -n 's/^scheme = "\(.*\)"/\1/p' "$MARS_THEME_SETTINGS" >> "$(dirname "$0")/applied""#;
const LOCKING_MARS_UI: &str = r#"lock="$(dirname "$6")/settings.pid"
exec 9>"$lock"
flock -x 9
echo $$ > "$lock"
sleep 3"#;
const TREES: &str = include_str!("fixtures/wallpaper_trees.json");
const TREES_URL: &str = "https://api.github.com/repos/dharmx/walls/git/trees/HEAD?recursive=1";
const PICTURE_URL: &str =
    "https://raw.githubusercontent.com/dharmx/walls/HEAD/abstract/a_face%20in%20blue.png";
const LISTINGS: &str = "cache/mars/wallpapers";
const TINTED_ICONS_URL: &str =
    "https://raw.githubusercontent.com/marsian83/mars-tinted-icons/main/icons.json";
const TINTED_ICONS: &str = "cache/mars/tinted-icons";
const REPO_LISTINGS: &str = "cache/mars/wallpapers/repos";

struct Home {
    root: PathBuf,
}

impl Home {
    fn new(name: &str) -> Home {
        let root =
            std::env::temp_dir().join(format!("mars-core-theme-{}-{name}", std::process::id()));
        common::remove_dir_if_present(&root);
        for folder in [
            "prefix/share/mars/theme/schemes",
            ".config/mars/theme",
            "prefix/share/mars/theme/templates",
            "data",
            "bin",
            "replay",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("prefix/share/mars/theme/base.toml"), BASE).unwrap();
        fs::write(
            root.join("prefix/share/mars/theme/templates/colors.css"),
            COLORS_TEMPLATE,
        )
        .unwrap();
        let schemes = root.join("prefix/share/mars/theme/schemes");
        fs::write(schemes.join("mars.toml"), MARS).unwrap();
        for (id, name, bg) in [
            ("arctic", "Arctic", "#101820"),
            ("ember", "Ember", "#201010"),
        ] {
            let scheme = MARS
                .replace("\"Mars\"", &format!("\"{name}\""))
                .replace("#2E3440", bg);
            fs::write(schemes.join(format!("{id}.toml")), scheme).unwrap();
        }
        let bin = root.join("bin");
        logging_script(&bin, "mars-theme", "exit 0");
        logging_script(&bin, "mars-recolour", "cp \"$1\" \"$2\"");
        logging_script(
            &bin,
            "curl",
            "while [ $# -gt 1 ]; do [ \"$1\" = -o ] && out=$2; shift; done\nprintf '\\211PNG\\r\\n\\032\\npicture' > \"$out\"\nprintf 200",
        );
        logging_script(&bin, "mars-ui", "sleep 5");
        Home { root }
    }

    fn path(&self, under: &str) -> PathBuf {
        self.root.join(under)
    }

    fn core(&self, modules: &str) -> Core {
        self.core_over(modules, &self.path("prefix"))
    }

    fn core_over(&self, modules: &str, prefix: &Path) -> Core {
        let path = format!("{}:/usr/bin:/bin", self.path("bin").display());
        Core::start_with(
            &["--modules", modules],
            &[
                ("MARS_PREFIX", prefix.to_str().unwrap()),
                ("XDG_CONFIG_HOME", self.path(".config").to_str().unwrap()),
                ("XDG_DATA_HOME", self.path("data").to_str().unwrap()),
                (
                    "MARS_CORE_HTTP_REPLAY",
                    self.path("replay").to_str().unwrap(),
                ),
                ("HOME", self.root.to_str().unwrap()),
                ("PATH", path.as_str()),
            ],
        )
    }

    fn real_prefix(&self) -> PathBuf {
        let prefix = self.path("real-prefix");
        let share = prefix.join("share/mars");
        if !share.exists() {
            fs::create_dir_all(&share).unwrap();
            let repo = Path::new(REAL_REPO);
            symlink(repo.join("theme"), share.join("theme")).unwrap();
            symlink(
                repo.join("src/mars-shell/ui/feels.json"),
                share.join("feels.json"),
            )
            .unwrap();
        }
        prefix
    }

    fn settings(&self) -> String {
        fs::read_to_string(self.path(".config/mars/settings.toml")).unwrap_or_default()
    }

    fn calls_of(&self, program: &str) -> usize {
        calls(&self.path("bin"))
            .iter()
            .filter(|call| call.split(' ').next() == Some(program))
            .count()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.root);
    }
}

fn scheme_ids(socket: &Path) -> Vec<String> {
    let listing = snap(socket, "theme.schemes");
    let Some(schemes) = listing["schemes"].as_array() else {
        return Vec::new();
    };
    schemes
        .iter()
        .map(|scheme| scheme["id"].as_str().unwrap().to_string())
        .collect()
}

fn files_in(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn wallpaper_files(core: &Core) -> Vec<String> {
    assert!(core.dir.join("state/mars/wallpaper").is_dir());
    files_in(&core.dir.join("state/mars/wallpaper"))
}

#[test]
fn schemes_follow_their_folder_and_broken_files_are_skipped() {
    let home = Home::new("schemes");
    let core = home.core("theme");
    let socket = core.socket();
    eventually(SHORT_WAIT, || {
        scheme_ids(&socket) == ["arctic", "ember", "mars"]
    });
    let theme = snap(&socket, "theme");
    assert_eq!(
        (theme["scheme"].clone(), theme["accent"].clone()),
        (json!("mars"), json!(""))
    );
    let listing = snap(&socket, "theme.schemes");
    assert_eq!(listing["recolour"], json!(["dharmx/walls"]));
    assert_eq!(
        listing["schemes"][0]["palette"].as_array().unwrap().len(),
        17
    );
    assert_eq!(listing["schemes"][2]["tags"], json!(["cool"]));
    assert_eq!(listing["schemes"][2]["syntax"]["keyword"], "#81A1C1");
    let ansi = listing["schemes"][2]["ansi"].as_array().unwrap();
    assert_eq!(
        (ansi.len(), ansi[1].clone(), ansi[8].clone()),
        (16, json!("#BF616A"), json!("#7184AA"))
    );
    let schemes = home.path("prefix/share/mars/theme/schemes");
    fs::write(schemes.join("broken.toml"), "name = \"Broken\n").unwrap();
    fs::write(
        schemes.join("polar.toml"),
        MARS.replace("\"Mars\"", "\"Polar\""),
    )
    .unwrap();
    eventually(SHORT_WAIT, || {
        scheme_ids(&socket) == ["arctic", "ember", "mars", "polar"]
    });
    fs::remove_file(schemes.join("polar.toml")).unwrap();
    eventually(SHORT_WAIT, || {
        scheme_ids(&socket) == ["arctic", "ember", "mars"]
    });
    fs::write(
        home.path("prefix/share/mars/theme/base.toml"),
        "default = \"mars\"\nrecolour = []\n",
    )
    .unwrap();
    eventually(SHORT_WAIT, || {
        snap(&socket, "theme.schemes")["recolour"] == json!([])
    });
}

#[test]
fn choosing_a_scheme_writes_settings_and_runs_mars_theme() {
    let home = Home::new("set");
    fs::write(
        home.path(".config/mars/settings.toml"),
        "[sound]\nlimit = 1.5\n",
    )
    .unwrap();
    let core = home.core("theme");
    let mut client = core.client(Role::Ctl);
    let done = client
        .call("theme.set", json!({"scheme": "mars", "accent": "green"}))
        .unwrap();
    assert_eq!(done.unwrap(), json!({}));
    let settings = home.settings();
    assert!(settings.contains("scheme = \"mars\""), "{settings}");
    assert!(settings.contains("accent = \"green\""), "{settings}");
    assert!(settings.contains("limit = 1.5"), "{settings}");
    let theme = snap(&core.socket(), "theme");
    assert_eq!(theme["accent"], "green");
    assert_eq!(
        theme["colors"]["accent"], "#A3BE8C",
        "shown before mars-theme runs"
    );
    let palette = theme["palette"].as_array().unwrap();
    assert_eq!(palette.len(), 17);
    assert_eq!(palette[0], "#2E3440");
    assert_eq!(
        palette[8], "#A3BE8C",
        "the chosen accent takes the accent's place"
    );
    eventually(SHORT_WAIT, || home.calls_of("mars-theme") == 1);
    let cleared = client.call("theme.set", json!({"accent": ""})).unwrap();
    assert_eq!(cleared.unwrap(), json!({}));
    assert!(!home.settings().contains("accent"), "{}", home.settings());
    let theme = snap(&core.socket(), "theme");
    assert_eq!(theme["accent"], "");
    assert_eq!(theme["colors"]["accent"], "#88C0D0");
    assert_eq!(theme["palette"][8], "#88C0D0");
    let unknown = client
        .call("theme.set", json!({"scheme": "../mars"}))
        .unwrap();
    assert_eq!(unknown.unwrap_err().code, "not_found");
    let role = client
        .call("theme.set", json!({"accent": "border_glow"}))
        .unwrap();
    assert_eq!(role.unwrap_err().code, "bad_request");
    eventually(SHORT_WAIT, || home.calls_of("mars-theme") == 2);
}

#[test]
fn with_nothing_chosen_the_shown_file_is_what_mars_theme_linked() {
    let home = Home::new("linked");
    symlink(
        "/pictures/before.png",
        home.path(".config/mars/theme/wallpaper"),
    )
    .unwrap();
    let core = home.core("wallpaper");
    assert_eq!(
        snap(&core.socket(), "wallpaper")["file"],
        "/pictures/before.png",
        "nothing set through Settings: what mars-theme linked"
    );
}

#[test]
fn favourites_keep_references_newest_first() {
    let home = Home::new("favourites");
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    let second =
        "https://media.githubusercontent.com/media/dharmx/walls/HEAD/lfs/a_lake%20at%20dusk.jpg";
    for (url, on) in [(PICTURE_URL, true), (second, true), (PICTURE_URL, true)] {
        client
            .call(
                "wallpaper.favourite",
                json!({"scheme": "mars", "url": url, "on": on}),
            )
            .unwrap()
            .unwrap();
    }
    let favourites = snap(&core.socket(), "wallpaper")["favourites"].clone();
    assert_eq!(
        favourites,
        json!({"mars": [
            {
                "url": PICTURE_URL,
                "name": "a face in blue",
                "origin": "dharmx/walls/abstract/a_face in blue.png",
                "made_for": [],
            },
            {
                "url": second,
                "name": "a lake at dusk",
                "origin": "dharmx/walls/lfs/a_lake at dusk.jpg",
                "made_for": [],
            },
        ]})
    );
    let settings = home.settings();
    assert!(settings.contains("[wallpaper.favourites]"), "{settings}");
    client
        .call(
            "wallpaper.favourite",
            json!({"scheme": "mars", "url": PICTURE_URL, "on": false}),
        )
        .unwrap()
        .unwrap();
    client
        .call(
            "wallpaper.favourite",
            json!({"scheme": "mars", "url": second, "on": false}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(snap(&core.socket(), "wallpaper")["favourites"], json!({}));
    assert!(!home.settings().contains("lake"), "{}", home.settings());
}

#[test]
fn an_own_picture_is_never_a_favourite() {
    let home = Home::new("favourite-own");
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    let own = client
        .call(
            "wallpaper.favourite",
            json!({"scheme": "mars", "url": "/home/me/Pictures/a.png", "on": true}),
        )
        .unwrap();
    assert_eq!(own.unwrap_err().code, "bad_request");
    assert!(
        core.dir.join("state/mars/wallpaper").read_dir().is_err(),
        "no picture is kept"
    );
}

fn applied_schemes(home: &Home) -> Vec<String> {
    fs::read_to_string(home.path("bin/applied"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn trying_core(home: &Home, window_seconds: &str) -> Core {
    logging_script(&home.path("bin"), "mars-theme", RECORDING_MARS_THEME);
    logging_script(
        &home.path("bin"),
        "mars-ui",
        &format!("sleep {window_seconds}"),
    );
    let core = home.core("theme,wallpaper,settings");
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.set", json!({"scheme": "mars"}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || applied_schemes(home) == ["mars"]);
    core
}

fn scheme_and_trying(socket: &Path) -> (Value, Value) {
    let theme = snap(socket, "theme");
    (theme["scheme"].clone(), theme["trying"].clone())
}

#[test]
fn a_scheme_schedule_is_tried_saved_and_disabled_without_forgetting_the_choices() {
    let home = Home::new("schedule");
    logging_script(
        &home.path("bin"),
        "mars-nightlight",
        r#"[ "$*" = "--scheme-times 07:15-19:00" ] || exit 2
echo day 100 4102444800"#,
    );
    let mut core = trying_core(&home, "30");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    let saved = home.settings();
    assert_eq!(snap(&socket, "theme.schedule")["mode"], "off");
    assert_eq!(home.calls_of("mars-nightlight"), 0);
    let plan = json!({"mode": "custom", "day": "arctic", "night": "ember", "from": "07:15"});
    client
        .call("theme.schedule", plan.clone())
        .unwrap()
        .unwrap();
    assert_eq!(scheme_and_trying(&socket), (json!("arctic"), json!(true)));
    assert_eq!(snap(&socket, "theme.schedule")["phase"], "day");
    assert_eq!(home.settings(), saved);
    client.call("settings.revert", json!({})).unwrap().unwrap();
    assert_eq!(snap(&socket, "theme.schedule")["mode"], "off");
    assert_eq!(scheme_and_trying(&socket), (json!("mars"), json!(false)));
    client.call("theme.schedule", plan).unwrap().unwrap();
    client.call("settings.save", json!({})).unwrap().unwrap();
    assert!(home.settings().contains("schedule = \"custom\""));
    assert_eq!(scheme_and_trying(&socket), (json!("arctic"), json!(false)));
    client
        .call("theme.try", json!({"scheme": "mars"}))
        .unwrap()
        .unwrap();
    client.call("settings.save", json!({})).unwrap().unwrap();
    drop(client);
    core.restart();
    eventually(SHORT_WAIT, || {
        snap(&socket, "theme.schedule")["phase"] == "day"
    });
    assert_eq!(
        snap(&socket, "theme")["scheme"],
        "mars",
        "manual until the next edge"
    );
    let mut client = core.client(Role::Ctl);
    let before = home.calls_of("mars-nightlight");
    client
        .call("theme.schedule", json!({"mode": "off"}))
        .unwrap()
        .unwrap();
    client.call("settings.save", json!({})).unwrap().unwrap();
    let schedule = snap(&socket, "theme.schedule");
    assert_eq!(schedule["mode"], "off");
    assert_eq!(schedule["day"], "arctic");
    assert_eq!(schedule["night"], "ember");
    assert_eq!(schedule["from"], "07:15");
    assert_eq!(home.calls_of("mars-nightlight"), before);
}

#[test]
fn the_scheme_timer_switches_at_an_edge_and_keeps_a_compatible_accent() {
    let home = Home::new("schedule-timer");
    logging_script(
        &home.path("bin"),
        "mars-nightlight",
        r#"[ "$*" = "--scheme-times sunset" ] || exit 2
if [ -e "$HOME/evening" ]; then
    echo night 200 4102444800
else
    touch "$HOME/evening"
    echo day 100 $(($(date +%s) + 1))
fi"#,
    );
    fs::write(
        home.path(".config/mars/settings.toml"),
        "[theme]\nschedule = \"sunset\"\nscheme = \"arctic\"\nday = \"arctic\"\nnight = \"ember\"\naccent = \"green\"\nperiod_start = 100\n",
    )
    .unwrap();
    let core = home.core("theme");
    let socket = core.socket();
    eventually(LONG_WAIT, || snap(&socket, "theme")["scheme"] == "ember");
    assert_eq!(snap(&socket, "theme")["accent"], "green");
    assert_eq!(snap(&socket, "theme.schedule")["phase"], "night");
    assert!(home.settings().contains("period_start = 200"));
    assert_eq!(home.calls_of("mars-nightlight"), 2);
}

#[test]
fn a_switch_due_during_a_preview_waits_until_that_preview_ends() {
    let home = Home::new("schedule-preview");
    logging_script(
        &home.path("bin"),
        "mars-nightlight",
        r#"cat "$HOME/period""#,
    );
    fs::write(home.path("period"), "day 100 4102444800").unwrap();
    let core = trying_core(&home, "30");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    let plan = json!({"mode": "sunset", "day": "arctic", "night": "ember"});
    client.call("theme.schedule", plan).unwrap().unwrap();
    client.call("settings.save", json!({})).unwrap().unwrap();
    let before = home.settings();
    client
        .call("theme.try", json!({"scheme": "mars"}))
        .unwrap()
        .unwrap();
    fs::write(home.path("period"), "night 200 4102444800").unwrap();
    fs::write(
        home.path("prefix/share/mars/theme/schemes/other.toml"),
        MARS,
    )
    .unwrap();
    eventually(SHORT_WAIT, || {
        snap(&socket, "theme.schedule")["phase"].is_null()
    });
    assert_eq!(scheme_and_trying(&socket), (json!("mars"), json!(true)));
    assert_eq!(home.settings(), before);
    client.call("settings.revert", json!({})).unwrap().unwrap();
    assert_eq!(scheme_and_trying(&socket), (json!("ember"), json!(false)));
    assert_eq!(snap(&socket, "theme.schedule")["phase"], "night");
}

#[test]
fn bad_schedules_do_not_start_a_trial_or_change_the_scheme() {
    let home = Home::new("schedule-errors");
    logging_script(&home.path("bin"), "mars-nightlight", "echo no-place");
    let core = trying_core(&home, "30");
    let before = home.settings();
    let mut client = core.client(Role::Ctl);
    for (change, code) in [
        (json!({}), "bad_request"),
        (json!({"mode": "always"}), "bad_request"),
        (json!({"from": "24:00"}), "bad_request"),
        (json!({"to": "07:00"}), "bad_request"),
        (json!({"day": "../arctic"}), "not_found"),
        (
            json!({"mode": "sunset", "day": "arctic", "night": "ember"}),
            "unavailable",
        ),
    ] {
        let error = client.call("theme.schedule", change).unwrap().unwrap_err();
        assert_eq!(error.code, code);
    }
    assert_eq!(
        scheme_and_trying(&core.socket()),
        (json!("mars"), json!(false))
    );
    assert_eq!(home.settings(), before);
}

#[test]
fn closing_the_window_while_trying_puts_the_saved_choice_back() {
    let home = Home::new("try-exit");
    let core = trying_core(&home, "1");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    client.call("settings.open", json!({})).unwrap().unwrap();
    client
        .call("theme.try", json!({"scheme": "arctic"}))
        .unwrap()
        .unwrap();
    assert_eq!(scheme_and_trying(&socket), (json!("arctic"), json!(true)));
    assert!(
        home.settings().contains("scheme = \"mars\""),
        "{}",
        home.settings()
    );
    eventually(LONG_WAIT, || {
        applied_schemes(&home).last().map(String::as_str) == Some("arctic")
    });
    eventually(LONG_WAIT, || {
        scheme_and_trying(&socket) == (json!("mars"), json!(false))
    });
    eventually(LONG_WAIT, || {
        applied_schemes(&home).last().map(String::as_str) == Some("mars")
    });
    assert!(!core.dir.join("trial-settings.toml").exists());
}

#[test]
fn saving_a_tried_choice_keeps_it() {
    let home = Home::new("try-save");
    let core = trying_core(&home, "30");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.try", json!({"scheme": "ember", "accent": "green"}))
        .unwrap()
        .unwrap();
    let saved = snap(&socket, "theme")["saved"].clone();
    assert_eq!(
        (saved["scheme"].clone(), saved["accent"].clone()),
        (json!("mars"), json!(""))
    );
    assert!(
        saved["colors"]["bg"].is_string() && saved["palette"].is_array(),
        "{saved}"
    );
    eventually(LONG_WAIT, || {
        snap(&socket, "wallpaper")["saved"].is_object()
    });
    client.call("settings.save", json!({})).unwrap().unwrap();
    assert_eq!(scheme_and_trying(&socket), (json!("ember"), json!(false)));
    assert_eq!(snap(&socket, "theme")["saved"], Value::Null);
    eventually(LONG_WAIT, || snap(&socket, "wallpaper")["saved"].is_null());
    let settings = home.settings();
    assert!(
        settings.contains("scheme = \"ember\"") && settings.contains("accent = \"green\""),
        "{settings}"
    );
    assert!(!core.dir.join("trial-settings.toml").exists());
    eventually(LONG_WAIT, || {
        applied_schemes(&home).last().map(String::as_str) == Some("ember")
    });
}

#[test]
fn reverting_after_two_tries_lands_on_the_saved_choice() {
    let home = Home::new("try-revert");
    let core = trying_core(&home, "30");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    for scheme in ["arctic", "ember"] {
        client
            .call("theme.try", json!({"scheme": scheme}))
            .unwrap()
            .unwrap();
    }
    client.call("settings.revert", json!({})).unwrap().unwrap();
    assert_eq!(scheme_and_trying(&socket), (json!("mars"), json!(false)));
    assert_eq!(bg_of(&socket), "#2E3440");
    eventually(LONG_WAIT, || {
        applied_schemes(&home).last().map(String::as_str) == Some("mars")
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        applied_schemes(&home).last().map(String::as_str),
        Some("mars")
    );
    assert!(home.settings().contains("scheme = \"mars\""));
}

#[test]
fn the_saved_wallpaper_survives_a_trial() {
    let home = Home::new("try-wallpaper");
    let core = trying_core(&home, "30");
    let mut client = core.client(Role::Ctl);
    set_from_github(&mut client);
    let saved = wallpaper_files(&core);
    let shown_file = || snap(&core.socket(), "wallpaper")["file"].clone();
    let saved_file = shown_file();
    assert!(
        saved_file
            .as_str()
            .unwrap()
            .starts_with(core.dir.join("state/mars/wallpaper").to_str().unwrap()),
        "{saved_file}"
    );
    let try_picture = |client: &mut Client, number: u32| {
        let url = format!("{PICTURE_URL}?{number}");
        client
            .call("wallpaper.try", json!({"url": url}))
            .unwrap()
            .unwrap();
    };
    try_picture(&mut client, 1);
    assert_ne!(shown_file(), saved_file, "the tried picture shows at once");
    try_picture(&mut client, 2);
    client
        .call("wallpaper.strength", json!({"value": 0.5, "try": true}))
        .unwrap()
        .unwrap();
    let during = wallpaper_files(&core);
    assert!(
        saved.iter().all(|file| during.contains(file)),
        "{saved:?} in {during:?}"
    );
    assert!(during.len() >= 4, "the tried picture too: {during:?}");
    let settings = home.settings();
    assert!(
        settings.contains(&saved[0]) && !settings.contains("strength = 0.5"),
        "{settings}"
    );
    client.call("settings.revert", json!({})).unwrap().unwrap();
    eventually(SHORT_WAIT, || shown_file() == saved_file);
    eventually(LONG_WAIT, || wallpaper_files(&core) == saved);

    try_picture(&mut client, 3);
    client.call("settings.save", json!({})).unwrap().unwrap();
    let kept = wallpaper_files(&core);
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(saved.iter().all(|file| !kept.contains(file)));
    assert!(
        home.settings().contains("a_face in blue.png?3"),
        "{}",
        home.settings()
    );
}

#[test]
fn a_window_from_before_a_core_restart_still_puts_the_trial_back() {
    let home = Home::new("try-restart");
    let mut core = trying_core(&home, "30");
    logging_script(&home.path("bin"), "mars-ui", LOCKING_MARS_UI);
    let mut client = core.client(Role::Ctl);
    client.call("settings.open", json!({})).unwrap().unwrap();
    eventually(SHORT_WAIT, || {
        fs::read_to_string(core.dir.join("settings.pid")).is_ok_and(|pid| !pid.trim().is_empty())
    });
    client
        .call("theme.try", json!({"scheme": "arctic"}))
        .unwrap()
        .unwrap();
    drop(client);
    core.stop();
    core.restart();
    let socket = core.socket();
    eventually(SHORT_WAIT, || scheme_and_trying(&socket).1 == true);
    assert_eq!(
        scheme_and_trying(&socket).0,
        "arctic",
        "the window is still open"
    );
    eventually(LONG_WAIT, || {
        scheme_and_trying(&socket) == (json!("mars"), json!(false))
    });
}

#[test]
fn a_command_that_finds_a_window_from_before_this_core_keeps_its_trial() {
    let home = Home::new("try-adopted");
    let core = trying_core(&home, "30");
    let socket = core.socket();
    let mut window = std::process::Command::new("sh")
        .args(["-c", LOCKING_MARS_UI, "mars-ui"])
        .args(["--app", "settings", "--profile", "dev", "--socket"])
        .arg(&socket)
        .spawn()
        .unwrap();
    eventually(SHORT_WAIT, || {
        fs::read_to_string(core.dir.join("settings.pid"))
            .is_ok_and(|pid| pid.trim() == window.id().to_string())
    });
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.try", json!({"scheme": "arctic"}))
        .unwrap()
        .unwrap();
    client.call("settings.open", json!({})).unwrap().unwrap();
    assert_eq!(snap(&socket, "settings.window")["open"], true);
    eventually(LONG_WAIT, || {
        applied_schemes(&home).last().map(String::as_str) == Some("arctic")
    });
    assert_eq!(
        scheme_and_trying(&socket),
        (json!("arctic"), json!(true)),
        "the window it is tried in was only found, not opened"
    );
    window.wait().unwrap();
    eventually(LONG_WAIT, || {
        scheme_and_trying(&socket) == (json!("mars"), json!(false))
    });
    assert_eq!(home.calls_of("mars-ui"), 0);
}

#[test]
fn opening_settings_over_a_left_over_trial_puts_it_back_first() {
    let home = Home::new("try-left");
    let core = trying_core(&home, "30");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.try", json!({"scheme": "ember"}))
        .unwrap()
        .unwrap();
    assert_eq!(scheme_and_trying(&socket).1, true);
    client.call("settings.open", json!({})).unwrap().unwrap();
    eventually(SHORT_WAIT, || {
        scheme_and_trying(&socket) == (json!("mars"), json!(false))
    });
    eventually(SHORT_WAIT, || home.calls_of("mars-ui") == 1);
}

#[test]
fn saved_wallpapers_move_out_of_the_folded_data_folder() {
    let home = Home::new("moved");
    let old = home.path("data/mars/wallpaper");
    fs::create_dir_all(&old).unwrap();
    for name in ["1-original.png", "1.jpg", "2.jpg"] {
        fs::write(old.join(name), b"\x89PNG\r\n\x1a\nkept").unwrap();
    }
    fs::write(
        home.path(".config/mars/settings.toml"),
        format!(
            "[theme]\nscheme = \"mars\"\n\n[wallpaper]\nfile = \"{0}/1.jpg\"\noriginal = \"{0}/1-original.png\"\nfollow = false\n",
            old.display()
        ),
    )
    .unwrap();
    let core = home.core("theme,wallpaper");
    let new = core.dir.join("state/mars/wallpaper");
    eventually(SHORT_WAIT, || !old.exists());
    assert_eq!(wallpaper_files(&core), ["1-original.png", "1.jpg"]);
    let settings = home.settings();
    assert!(
        settings.contains(&format!("file = \"{}/1.jpg\"", new.display())),
        "{settings}"
    );
    assert!(settings.contains("follow = false"), "{settings}");
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
}

const NORDIC_TREES_URL: &str =
    "https://api.github.com/repos/linuxdotexe/nordic-wallpapers/git/trees/HEAD?recursive=1";

fn scheme_picked(core: &Core, scheme: &str) -> Value {
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.try", json!({"scheme": scheme, "wallpaper": true}))
        .unwrap()
        .unwrap()
}

fn tried_origin(core: &Core) -> Value {
    snap(&core.socket(), "wallpaper")["origin"].clone()
}

#[test]
fn a_picked_scheme_brings_its_first_favourite() {
    let home = Home::new("pick-favourite");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    client
        .call(
            "wallpaper.favourite",
            json!({"scheme": "ember", "url": PICTURE_URL, "on": true}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        scheme_picked(&core, "ember"),
        json!({"wallpaper": "changed"})
    );
    assert_eq!(snap(&core.socket(), "theme")["scheme"], "ember");
    assert_eq!(
        tried_origin(&core),
        "dharmx/walls/abstract/a_face in blue.png"
    );
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    assert_eq!(
        home.calls_of("mars-recolour"),
        1,
        "not made for ember: recoloured"
    );
    assert!(
        !home.settings().contains("origin"),
        "only tried: {}",
        home.settings()
    );
}

#[test]
fn a_picked_scheme_brings_the_first_picture_of_its_collection() {
    let home = Home::new("pick-catalog");
    recorded(&home, NORDIC_TREES_URL, TREES);
    let core = home.core("theme,wallpaper");
    assert_eq!(
        scheme_picked(&core, "arctic"),
        json!({"wallpaper": "changed"})
    );
    assert_eq!(
        tried_origin(&core),
        "linuxdotexe/nordic-wallpapers/abstract/a_black_and_white_drawing_of_a_person_with_a_blindfold.png"
    );
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    assert_eq!(
        home.calls_of("mars-recolour"),
        0,
        "made for the scheme: as it is"
    );
}

fn scheme_shipping(home: &Home, id: &str, picture: &str) {
    let origin = format!("alice/walls/{picture}");
    let scheme = MARS.replace("\"Mars\"", &format!("\"{id}\"")).replace(
        "wallpapers = [",
        &format!("default_wallpaper = \"{origin}\"\nwallpapers = ["),
    );
    let schemes = home.path("prefix/share/mars/theme/schemes");
    fs::write(schemes.join(format!("{id}.toml")), scheme).unwrap();
    let folder = home.path("prefix/share/mars/wallpapers/alice/walls");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(picture), "").unwrap();
}

fn shipping_scheme_added(home: &Home) {
    scheme_shipping(home, "shipping", "sky.jpg");
}

#[test]
fn a_picked_scheme_shows_the_picture_it_ships_before_one_of_its_collection() {
    let home = Home::new("pick-shipped");
    recorded(&home, NORDIC_TREES_URL, TREES);
    shipping_scheme_added(&home);
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.set", json!({"scheme": "arctic", "wallpaper": true}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    let arctic = tried_origin(&core);
    let downloads = home.calls_of("curl");
    assert_eq!(
        scheme_picked(&core, "shipping"),
        json!({"wallpaper": "changed"})
    );
    let tried = snap(&core.socket(), "wallpaper");
    assert_eq!(tried["origin"], "alice/walls/sky.jpg");
    assert_eq!(
        tried["file"],
        json!(home.path("prefix/share/mars/wallpapers/alice/walls/sky.jpg"))
    );
    assert_eq!(tried["saved"]["origin"], arctic);
    assert_eq!(home.calls_of("curl"), downloads);
    assert_eq!(
        scheme_picked(&core, "shipping"),
        json!({"wallpaper": "kept"})
    );
    assert_eq!(wallpaper_files(&core).len(), 1, "the saved one is kept");
}

#[test]
fn a_shipped_picture_follows_a_chosen_accent_and_the_scheme() {
    let home = Home::new("shipped-accent");
    shipping_scheme_added(&home);
    scheme_shipping(&home, "coast", "sea.jpg");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let mut call = |verb: &str, args: Value| client.call(verb, args).unwrap().unwrap();
    let wallpaper = || snap(&core.socket(), "wallpaper");
    let shipped = json!(home.path("prefix/share/mars/wallpapers/alice/walls/sky.jpg"));
    call("theme.set", json!({"scheme": "shipping"}));
    eventually(LONG_WAIT, || wallpaper()["file"] == shipped);
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    assert_eq!(home.calls_of("mars-recolour"), 0);

    call("theme.set", json!({"accent": "green"}));
    eventually(LONG_WAIT, || wallpaper()["recolour"] == true);
    assert_ne!(wallpaper()["file"], shipped);
    assert_eq!(wallpaper()["origin"], "alice/walls/sky.jpg");
    assert_eq!(wallpaper_files(&core).len(), 1);
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 2);

    call("wallpaper.follow", json!({"on": false}));
    eventually(LONG_WAIT, || wallpaper()["file"] == shipped);
    eventually(LONG_WAIT, || wallpaper_files(&core).is_empty());
    call("wallpaper.follow", json!({"on": true}));
    eventually(LONG_WAIT, || wallpaper()["recolour"] == true);
    call("theme.set", json!({"scheme": "coast"}));
    eventually(LONG_WAIT, || wallpaper()["origin"] == "alice/walls/sea.jpg");
    eventually(LONG_WAIT, || wallpaper_files(&core).len() == 1);
    assert_eq!(wallpaper()["recolour"], true);

    let applied = home.calls_of("mars-theme");
    call("theme.set", json!({"scheme": "mars"}));
    eventually(LONG_WAIT, || home.calls_of("mars-theme") > applied);
    let kept = wallpaper()["file"].clone();
    assert!(Path::new(kept.as_str().unwrap()).is_file(), "{kept}");
    assert_eq!(wallpaper()["origin"], "alice/walls/sea.jpg");

    call("theme.set", json!({"scheme": "shipping"}));
    eventually(LONG_WAIT, || wallpaper()["origin"] == "alice/walls/sky.jpg");
    call("theme.set", json!({"accent": ""}));
    eventually(LONG_WAIT, || wallpaper()["file"] == shipped);
    eventually(LONG_WAIT, || wallpaper_files(&core).is_empty());
}

#[test]
fn picking_the_shipped_picture_clears_the_pick_so_the_wallpaper_follows_the_theme_again() {
    let home = Home::new("pick-default");
    shipping_scheme_added(&home);
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let mut call = |verb: &str, args: Value| client.call(verb, args).unwrap();
    let wallpaper = || snap(&core.socket(), "wallpaper");
    let shipped = json!(home.path("prefix/share/mars/wallpapers/alice/walls/sky.jpg"));
    let offered = |shown: bool| {
        json!({
            "scheme": "shipping",
            "origin": "alice/walls/sky.jpg",
            "made_for": ["shipping"],
            "shown": shown,
        })
    };
    eventually(LONG_WAIT, || wallpaper()["busy"] == false);
    assert_eq!(wallpaper()["shipped"], Value::Null, "mars ships none");
    call("theme.set", json!({"scheme": "shipping"})).unwrap();
    eventually(LONG_WAIT, || wallpaper()["shipped"] == offered(true));

    assert_eq!(
        call("wallpaper.set", json!({"url": PICTURE_URL})).unwrap(),
        json!({})
    );
    assert_eq!(wallpaper()["shipped"], offered(false));
    assert_eq!(wallpaper_files(&core).len(), 2);

    assert_eq!(
        call("wallpaper.set", json!({"shipped": true})).unwrap(),
        json!({})
    );
    let state = wallpaper();
    assert_eq!(state["shipped"], offered(true));
    assert_eq!(state["file"], shipped);
    assert_eq!(state["origin"], "alice/walls/sky.jpg");
    assert!(!home.settings().contains("origin ="), "{}", home.settings());
    eventually(LONG_WAIT, || wallpaper_files(&core).is_empty());

    let applied = home.calls_of("mars-theme");
    assert_eq!(
        call("wallpaper.set", json!({"shipped": true})).unwrap(),
        json!({})
    );
    assert_eq!(home.calls_of("mars-theme"), applied, "already shown: kept");
    let mixed = call(
        "wallpaper.set",
        json!({"shipped": true, "url": PICTURE_URL}),
    );
    assert_eq!(mixed.unwrap_err().code, "bad_request");

    call("theme.set", json!({"scheme": "mars"})).unwrap();
    eventually(LONG_WAIT, || wallpaper()["shipped"] == Value::Null);
    let none = call("wallpaper.set", json!({"shipped": true}));
    assert_eq!(none.unwrap_err().code, "not_found");
}

#[test]
fn the_default_tile_is_shown_only_for_the_picture_its_own_scheme_ships() {
    let home = Home::new("shipped-own");
    shipping_scheme_added(&home);
    scheme_shipping(&home, "coast", "sea.jpg");
    let walls = home.path("prefix/share/mars/wallpapers/alice/walls");
    let settings_with = |picture: &str| {
        format!(
            "[theme]\nscheme = \"shipping\"\naccent = \"green\"\n\n[wallpaper]\nfile = \"{0}/recoloured.jpg\"\noriginal = \"{0}/{picture}\"\norigin = \"alice/walls/{picture}\"\nmade_for = \"#00ff00@0.85\"\n",
            walls.display()
        )
    };
    let shown_with = |picture: &str| {
        fs::write(
            home.path(".config/mars/settings.toml"),
            settings_with(picture),
        )
        .unwrap();
        let path = format!("{}:/usr/bin:/bin", home.path("bin").display());
        let core = Core::start_with(
            &["--modules", "theme,wallpaper", "--observe"],
            &[
                ("MARS_PREFIX", home.path("prefix").to_str().unwrap()),
                ("XDG_CONFIG_HOME", home.path(".config").to_str().unwrap()),
                ("XDG_DATA_HOME", home.path("data").to_str().unwrap()),
                ("HOME", home.root.to_str().unwrap()),
                ("PATH", path.as_str()),
            ],
        );
        let mut shipped = Value::Null;
        eventually(LONG_WAIT, || {
            shipped = snap(&core.socket(), "wallpaper")["shipped"].clone();
            !shipped.is_null()
        });
        assert_eq!(shipped["origin"], "alice/walls/sky.jpg");
        shipped["shown"].clone()
    };
    assert_eq!(shown_with("sky.jpg"), true, "its own, recoloured");
    assert_eq!(shown_with("sea.jpg"), false, "coast's, not shipping's");
}

#[test]
fn with_a_chosen_accent_a_picked_scheme_recolours_its_own_picture() {
    let home = Home::new("pick-accent");
    recorded(&home, NORDIC_TREES_URL, TREES);
    let core = home.core("theme,wallpaper");
    let recolours = || snap(&core.socket(), "wallpaper")["recolours"].clone();
    assert_eq!(
        recolours(),
        json!({"made_for_scheme": false, "other": true})
    );
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.set", json!({"accent": "green"}))
        .unwrap()
        .unwrap();
    eventually(SHORT_WAIT, || {
        recolours() == json!({"made_for_scheme": true, "other": true})
    });
    assert_eq!(
        scheme_picked(&core, "arctic"),
        json!({"wallpaper": "changed"})
    );
    eventually(LONG_WAIT, || home.calls_of("mars-recolour") == 1);
    let wallpaper = snap(&core.socket(), "wallpaper");
    assert_eq!(wallpaper["recolour"], true, "it follows the green accent");
}

#[test]
fn a_picture_made_for_the_scheme_is_recoloured_only_while_it_follows_a_chosen_accent() {
    let home = Home::new("made-for-follows");
    recorded(&home, NORDIC_TREES_URL, TREES);
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let recolour = || snap(&core.socket(), "wallpaper")["recolour"].clone();
    let mut call = |verb: &str, args: Value| client.call(verb, args).unwrap().unwrap();
    call("theme.set", json!({"scheme": "arctic", "wallpaper": true}));
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    let original = wallpaper_files(&core);
    assert_eq!(original.len(), 1, "{original:?}");
    assert_eq!(recolour(), false);

    call("theme.set", json!({"accent": "green"}));
    eventually(LONG_WAIT, || wallpaper_files(&core).len() == 2);
    assert_eq!(home.calls_of("mars-recolour"), 1);
    eventually(SHORT_WAIT, || recolour() == true);

    call("theme.set", json!({"accent": ""}));
    eventually(LONG_WAIT, || wallpaper_files(&core) == original);
    eventually(SHORT_WAIT, || recolour() == false);

    call("theme.set", json!({"accent": "green"}));
    eventually(LONG_WAIT, || wallpaper_files(&core).len() == 2);
    assert_eq!(home.calls_of("mars-recolour"), 2);
    call("wallpaper.follow", json!({"on": false}));
    eventually(LONG_WAIT, || wallpaper_files(&core) == original);
    eventually(SHORT_WAIT, || recolour() == false);
    assert_eq!(home.calls_of("mars-recolour"), 2);
}

fn plain_scheme_added(home: &Home) {
    let plain = MARS
        .replace("\"Mars\"", "\"Plain\"")
        .replace("wallpapers = [\"linuxdotexe/nordic-wallpapers\"]\n", "");
    fs::write(
        home.path("prefix/share/mars/theme/schemes/plain.toml"),
        plain,
    )
    .unwrap();
}

#[test]
fn the_topic_says_recolour_only_for_a_picture_shown_recoloured() {
    let home = Home::new("recolour-shown");
    recorded(&home, NORDIC_TREES_URL, TREES);
    plain_scheme_added(&home);
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let mut call = |verb: &str, args: Value| client.call(verb, args).unwrap().unwrap();
    call("theme.set", json!({"scheme": "arctic", "wallpaper": true}));
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    call("wallpaper.follow", json!({"on": false}));
    call("theme.set", json!({"scheme": "plain"}));
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 2);
    let wallpaper = snap(&core.socket(), "wallpaper");
    assert_eq!(
        wallpaper["recolours"],
        json!({"made_for_scheme": false, "other": true})
    );
    assert_eq!(
        wallpaper["recolour"], false,
        "not made for plain, but nothing recoloured it"
    );
    assert_eq!(home.calls_of("mars-recolour"), 0);
}

#[test]
fn a_recoloured_picture_with_no_origin_stays_recoloured() {
    let home = Home::new("no-origin");
    let old = home.path("data/mars/wallpaper");
    fs::create_dir_all(&old).unwrap();
    for name in ["1-original.png", "1.jpg"] {
        fs::write(old.join(name), b"\x89PNG\r\n\x1a\nkept").unwrap();
    }
    fs::write(
        home.path(".config/mars/settings.toml"),
        format!(
            "[theme]\nscheme = \"mars\"\n\n[wallpaper]\nfile = \"{0}/1.jpg\"\noriginal = \"{0}/1-original.png\"\nmade_for = \"#000000@0.85\"\n",
            old.display()
        ),
    )
    .unwrap();
    let core = home.core("theme,wallpaper");
    eventually(SHORT_WAIT, || !old.exists());
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.set", json!({"scheme": "arctic"}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 2);
    let settings = home.settings();
    assert!(settings.contains("/1.jpg\""), "{settings}");
    assert!(settings.contains("made_for"), "{settings}");
    assert_eq!(wallpaper_files(&core), ["1-original.png", "1.jpg"]);
    assert_eq!(snap(&core.socket(), "wallpaper")["recolour"], true);
}

#[test]
fn writing_the_wallpaper_table_drops_the_retired_recolour_key() {
    let home = Home::new("retired-recolour");
    fs::write(
        home.path(".config/mars/settings.toml"),
        "[wallpaper]\nrecolour = true\n",
    )
    .unwrap();
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    client
        .call("wallpaper.follow", json!({"on": false}))
        .unwrap()
        .unwrap();
    let settings = home.settings();
    assert!(settings.contains("follow = false"), "{settings}");
    assert!(!settings.contains("recolour"), "{settings}");
}

#[test]
fn a_scheme_with_no_pictures_keeps_the_wallpaper() {
    let home = Home::new("pick-none");
    plain_scheme_added(&home);
    let core = home.core("theme,wallpaper");
    assert_eq!(scheme_picked(&core, "plain"), json!({"wallpaper": "kept"}));
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    assert_eq!(home.calls_of("curl"), 0);
}

#[test]
fn offline_only_the_colours_change() {
    let home = Home::new("pick-offline");
    let core = home.core("theme,wallpaper");
    assert_eq!(
        scheme_picked(&core, "arctic"),
        json!({"wallpaper": "unavailable"})
    );
    assert_eq!(snap(&core.socket(), "theme")["scheme"], "arctic");
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 1);
    assert_eq!(tried_origin(&core), Value::Null);
}

#[test]
fn an_observing_core_changes_nothing() {
    let home = Home::new("observe");
    let path = format!("{}:/usr/bin:/bin", home.path("bin").display());
    let core = Core::start_with(
        &["--modules", "theme,wallpaper", "--observe"],
        &[
            ("MARS_PREFIX", home.path("prefix").to_str().unwrap()),
            ("XDG_CONFIG_HOME", home.path(".config").to_str().unwrap()),
            ("XDG_DATA_HOME", home.path("data").to_str().unwrap()),
            ("PATH", path.as_str()),
        ],
    );
    let mut client = core.client(Role::Ctl);
    for (verb, args) in [
        ("theme.set", json!({"scheme": "mars"})),
        ("wallpaper.set", json!({"url": PICTURE_URL})),
        ("wallpaper.follow", json!({"on": false})),
    ] {
        let refused = client.call(verb, args).unwrap();
        assert_eq!(refused.unwrap_err().code, "denied", "{verb}");
    }
    assert_eq!(home.settings(), "");
    assert!(calls(&home.path("bin")).is_empty());
}

fn sha1_hex(text: &str) -> String {
    bytes_sha1_hex(text.as_bytes())
}

fn bytes_sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            write!(hex, "{byte:02x}").unwrap();
            hex
        })
}

fn replayed(home: &Home, url: &str, answer: &Value) {
    let name = format!("{}.json", sha1_hex(url));
    fs::write(home.path("replay").join(name), answer.to_string()).unwrap();
}

fn recorded(home: &Home, url: &str, body: &str) {
    replayed(home, url, &json!({"status": 200, "body": body}));
}

fn refused(home: &Home, url: &str) {
    replayed(home, url, &json!({"status": 403}));
}

fn catalog_of(client: &mut Client, collection: &str) -> Value {
    client
        .call("wallpaper.catalog", json!({"repo": collection}))
        .unwrap()
        .unwrap()
}

fn listing_aged_past_its_hour(core: &Core, file_name: &str) {
    let two_hours_ago = SystemTime::now() - Duration::from_hours(2);
    fs::File::options()
        .write(true)
        .open(core.dir.join(REPO_LISTINGS).join(file_name))
        .unwrap()
        .set_modified(two_hours_ago)
        .unwrap();
}

fn listing_files(core: &Core) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(core.dir.join(REPO_LISTINGS))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_catalog_comes_from_github_once_then_from_the_cache() {
    let home = Home::new("catalog");
    recorded(&home, TREES_URL, TREES);
    let mut core = home.core("wallpaper");
    let old_collection_listing = core.dir.join(LISTINGS).join("dharmx__walls__outrun.json");
    fs::create_dir_all(core.dir.join(LISTINGS)).unwrap();
    fs::write(&old_collection_listing, r#"{"pictures": []}"#).unwrap();
    core.restart();
    let mut client = core.client(Role::Ctl);
    let first = catalog_of(&mut client, "dharmx/walls");
    let pictures = first["pictures"].as_array().unwrap();
    assert_eq!(pictures.len(), 4);
    assert!(
        pictures[3]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://media.githubusercontent.com/media/")
    );
    assert!(pictures.iter().all(|picture| picture.get("sha").is_none()));
    assert_eq!(listing_files(&core), ["dharmx__walls.json"]);
    assert!(
        !old_collection_listing.exists(),
        "a listing kept per collection goes once one is kept per repo"
    );
    common::remove_dir_if_present(&home.path("replay"));
    let again = catalog_of(&mut client, "dharmx/walls");
    assert_eq!(again, first);
    let offline = client
        .call("wallpaper.catalog", json!({"repo": "someone/else"}))
        .unwrap();
    assert_eq!(offline.unwrap_err().code, "unreachable");
    let bad = client
        .call("wallpaper.catalog", json!({"repo": "../walls"}))
        .unwrap();
    assert_eq!(bad.unwrap_err().code, "bad_request");
}

#[test]
fn folder_collections_of_one_repo_share_one_listing() {
    let home = Home::new("catalog-folders");
    recorded(&home, TREES_URL, TREES);
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    let abstract_pictures = catalog_of(&mut client, "dharmx/walls/abstract");
    assert_eq!(abstract_pictures["pictures"].as_array().unwrap().len(), 3);
    common::remove_dir_if_present(&home.path("replay"));
    let lake_folder = catalog_of(&mut client, "dharmx/walls/lfs");
    let lake = lake_folder["pictures"].as_array().unwrap();
    assert_eq!(
        lake.len(),
        1,
        "listed from the repo's kept listing, not asked again"
    );
    assert_eq!(lake[0]["origin"], "dharmx/walls/lfs/a_lake at dusk.jpg");
    assert_eq!(listing_files(&core), ["dharmx__walls.json"]);
}

#[test]
fn an_old_listing_answers_while_github_refuses() {
    let home = Home::new("catalog-stale");
    recorded(&home, TREES_URL, TREES);
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    let first = catalog_of(&mut client, "dharmx/walls");
    listing_aged_past_its_hour(&core, "dharmx__walls.json");
    refused(&home, TREES_URL);
    assert_eq!(catalog_of(&mut client, "dharmx/walls"), first);
    refused(&home, NORDIC_TREES_URL);
    let never_listed = client
        .call(
            "wallpaper.catalog",
            json!({"repo": "linuxdotexe/nordic-wallpapers"}),
        )
        .unwrap();
    assert_eq!(never_listed.unwrap_err().code, "failed");
}

fn gone(home: &Home, url: &str) {
    replayed(home, url, &json!({"status": 404}));
}

#[test]
fn an_old_listing_answers_while_github_fails() {
    let home = Home::new("catalog-server-trouble");
    recorded(&home, TREES_URL, TREES);
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    let first = catalog_of(&mut client, "dharmx/walls");
    listing_aged_past_its_hour(&core, "dharmx__walls.json");
    replayed(&home, TREES_URL, &json!({"status": 503}));
    assert_eq!(catalog_of(&mut client, "dharmx/walls"), first);
}

#[test]
fn an_old_listing_does_not_answer_once_the_repo_is_gone() {
    let home = Home::new("catalog-gone");
    recorded(&home, TREES_URL, TREES);
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    catalog_of(&mut client, "dharmx/walls");
    listing_aged_past_its_hour(&core, "dharmx__walls.json");
    gone(&home, TREES_URL);
    let answer = client
        .call("wallpaper.catalog", json!({"repo": "dharmx/walls"}))
        .unwrap();
    assert_eq!(answer.unwrap_err().code, "not_found");
}

#[test]
fn github_is_not_asked_again_right_after_it_could_not_answer() {
    let home = Home::new("catalog-unanswered");
    recorded(&home, TREES_URL, TREES);
    let core = home.core("wallpaper");
    let mut client = core.client(Role::Ctl);
    let first = catalog_of(&mut client, "dharmx/walls");
    listing_aged_past_its_hour(&core, "dharmx__walls.json");
    refused(&home, TREES_URL);
    assert_eq!(catalog_of(&mut client, "dharmx/walls"), first);
    gone(&home, TREES_URL);
    assert_eq!(
        catalog_of(&mut client, "dharmx/walls"),
        first,
        "asked again, the answer would be that the repo is gone"
    );
}

#[test]
fn a_scheme_pick_takes_a_listing_too_old_to_browse_without_asking_github() {
    let home = Home::new("pick-kept-listing");
    recorded(&home, NORDIC_TREES_URL, TREES);
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    catalog_of(&mut client, "linuxdotexe/nordic-wallpapers");
    listing_aged_past_its_hour(&core, "linuxdotexe__nordic-wallpapers.json");
    gone(&home, NORDIC_TREES_URL);
    assert_eq!(
        scheme_picked(&core, "arctic"),
        json!({"wallpaper": "changed"})
    );
    assert_eq!(
        tried_origin(&core),
        "linuxdotexe/nordic-wallpapers/abstract/a_black_and_white_drawing_of_a_person_with_a_blindfold.png"
    );
}

fn set_from_github(client: &mut Client) {
    let set = client
        .call("wallpaper.set", json!({"url": PICTURE_URL}))
        .unwrap();
    assert_eq!(set.unwrap(), json!({}));
}

#[test]
fn a_wallpaper_is_kept_alone_on_disk() {
    let home = Home::new("wallpaper");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    set_from_github(&mut client);
    let files = wallpaper_files(&core);
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files[0].ends_with("-original.png"), "{files:?}");
    assert_eq!(Path::new(&files[1]).extension(), Some("jpg".as_ref()));
    let settings = home.settings();
    assert!(
        settings.contains("origin = \"dharmx/walls/abstract/a_face in blue.png\""),
        "{settings}"
    );
    let state = snap(&core.socket(), "wallpaper");
    assert_eq!(state["name"], "a face in blue");
    assert_eq!(state["busy"], false);
    assert_eq!(state["follow"], true);
    assert!(state["bytes"].as_u64().unwrap() > 0);

    let picked = home.path("mine.png");
    fs::write(&picked, b"\x89PNG\r\n\x1a\nmine").unwrap();
    let own = client
        .call("wallpaper.set", json!({"path": picked.to_str().unwrap()}))
        .unwrap();
    assert_eq!(own.unwrap(), json!({}));
    let own_files = wallpaper_files(&core);
    assert_eq!(own_files.len(), 2, "{own_files:?}");
    assert!(
        own_files.iter().all(|file| !files.contains(file)),
        "the previous picture went: {own_files:?}"
    );
    assert!(picked.is_file(), "the user's own file stays");
    assert_eq!(
        home.calls_of("mars-recolour"),
        2,
        "a picture of your own is never made for a scheme"
    );

    let html = home.path("page.png");
    fs::write(&html, "<html></html>").unwrap();
    let wrong = client
        .call("wallpaper.set", json!({"path": html.to_str().unwrap()}))
        .unwrap();
    assert_eq!(wrong.unwrap_err().code, "failed");
    assert_eq!(wallpaper_files(&core).len(), 2);
}

fn own_picture_set(home: &Home, client: &mut Client) {
    let picked = home.path("mine.png");
    fs::write(&picked, b"\x89PNG\r\n\x1a\nmine").unwrap();
    let set = client
        .call("wallpaper.set", json!({"path": picked.to_str().unwrap()}))
        .unwrap();
    assert_eq!(set.unwrap(), json!({}));
}

fn favoured(client: &mut Client, on: bool) {
    let args = json!({"scheme": "ember", "url": PICTURE_URL, "on": on});
    client.call("wallpaper.favourite", args).unwrap().unwrap();
}

#[test]
fn a_favourite_stays_on_disk_and_is_downloaded_once() {
    let home = Home::new("kept-favourite");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    set_from_github(&mut client);
    favoured(&mut client, true);
    let original = wallpaper_files(&core).remove(0);
    let folder = core.dir.join("state/mars/wallpaper");
    let map = original.replace("-original.png", "-depth.png");
    fs::write(folder.join(&map), "").unwrap();
    let downloads = || fetched_urls(&home).len();
    let before = downloads();
    assert!(before > 0);

    own_picture_set(&home, &mut client);
    let kept = wallpaper_files(&core);
    assert!(kept.contains(&original), "{kept:?}");
    assert!(kept.contains(&map), "{kept:?}");
    assert_eq!(kept.len(), 4, "its recolour went: {kept:?}");

    set_from_github(&mut client);
    assert_eq!(downloads(), before, "the kept picture was used");
    assert!(home.settings().contains(&original), "{}", home.settings());

    favoured(&mut client, false);
    assert!(
        wallpaper_files(&core).contains(&original),
        "still the wallpaper"
    );
    own_picture_set(&home, &mut client);
    let left = wallpaper_files(&core);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(!left.contains(&original), "{left:?}");
}

fn yours_dir(core: &Core) -> PathBuf {
    core.dir.join("state/mars/wallpaper/yours")
}

fn picture_of_yours(home: &Home, name: &str, content: &str) -> PathBuf {
    let picture = home.path(name);
    fs::write(
        &picture,
        [b"\x89PNG\r\n\x1a\n".as_slice(), content.as_bytes()].concat(),
    )
    .unwrap();
    picture
}

fn kept_copy_of(core: &Core, picture: &Path) -> PathBuf {
    let sha = bytes_sha1_hex(&fs::read(picture).unwrap());
    yours_dir(core).join(format!("{sha}.png"))
}

fn chosen(client: &mut Client, verb: &str, picture: &Path) {
    let set = client
        .call(verb, json!({"path": picture.to_str().unwrap()}))
        .unwrap();
    assert_eq!(set.unwrap(), json!({}));
}

fn yours_listed(socket: &Path) -> Vec<(PathBuf, String)> {
    snap(socket, "wallpaper")["yours"]
        .as_array()
        .unwrap()
        .iter()
        .map(|picture| {
            (
                PathBuf::from(picture["path"].as_str().unwrap()),
                picture["name"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn file_origin(file: &Path) -> Value {
    json!(format!("file:{}", file.display()))
}

#[test]
fn a_picture_of_your_own_is_kept_once_newest_first_until_removed() {
    let home = Home::new("yours");
    let core = home.core("theme,wallpaper");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    let lake = picture_of_yours(&home, "a_lake.png", "lake");
    let dunes = picture_of_yours(&home, "dunes.png", "dunes");
    let lake_again = picture_of_yours(&home, "lake-copy.png", "lake");
    for picture in [&lake, &dunes, &lake_again] {
        chosen(&mut client, "wallpaper.set", picture);
    }
    let (kept_lake, kept_dunes) = (kept_copy_of(&core, &lake), kept_copy_of(&core, &dunes));
    assert_eq!(
        yours_listed(&socket),
        [
            (kept_lake.clone(), "a lake".to_string()),
            (kept_dunes.clone(), "dunes".to_string()),
        ],
        "the same picture chosen again moves to the front, kept once under its first name"
    );
    assert_eq!(files_in(&yours_dir(&core)).len(), 2);
    let state = snap(&socket, "wallpaper");
    assert_eq!(state["origin"], file_origin(&kept_lake));
    assert_eq!(state["name"], "a lake");
    assert!(
        [&lake, &dunes, &lake_again]
            .iter()
            .all(|picture| picture.is_file()),
        "the user's own files stay"
    );

    chosen(&mut client, "wallpaper.set", &kept_dunes);
    assert_eq!(yours_listed(&socket)[0].0, kept_dunes);
    assert_eq!(yours_listed(&socket).len(), 2);
    assert_eq!(files_in(&yours_dir(&core)).len(), 2, "no second copy");
    let state = snap(&socket, "wallpaper");
    assert_eq!(state["origin"], file_origin(&kept_dunes));
    assert_eq!(state["name"], "dunes");
    let shown = state["file"].clone();
    let original = wallpaper_files(&core)
        .into_iter()
        .find(|file| file.ends_with("-original.png"))
        .map(|file| core.dir.join("state/mars/wallpaper").join(file))
        .unwrap();
    let inode = |file: &Path| fs::metadata(file).unwrap().ino();
    assert_eq!(
        inode(&original),
        inode(&kept_dunes),
        "the original is the kept copy, linked, not a second copy"
    );

    removing_the_one_on_screen_keeps_it(
        &home,
        &socket,
        &mut client,
        (&kept_dunes, &shown, &original),
        &kept_lake,
    );
    let outside = client
        .call("wallpaper.yours_remove", json!({"path": dunes}))
        .unwrap();
    assert_eq!(outside.unwrap_err().code, "bad_request");
    assert!(dunes.is_file());
}

fn removing_the_one_on_screen_keeps_it(
    home: &Home,
    socket: &Path,
    client: &mut Client,
    on_screen: (&Path, &Value, &Path),
    kept_lake: &Path,
) {
    let (kept_dunes, shown, original) = on_screen;
    let removed = client
        .call("wallpaper.yours_remove", json!({"path": kept_dunes}))
        .unwrap();
    assert_eq!(removed.unwrap(), json!({}));
    assert!(!kept_dunes.exists());
    assert_eq!(
        yours_listed(socket),
        [(kept_lake.to_path_buf(), "a lake".to_string())]
    );
    let state = snap(socket, "wallpaper");
    assert_eq!(state["file"], *shown);
    assert!(
        Path::new(shown.as_str().unwrap()).is_file() && original.is_file(),
        "the picture on screen stays"
    );
    assert_eq!(state["origin"], file_origin(kept_dunes));
    assert_eq!(
        state["name"], "dunes",
        "the picture on screen keeps its name"
    );
    assert!(
        !home
            .settings()
            .contains(&format!("path = \"{}\"", kept_dunes.display())),
        "{}",
        home.settings()
    );

    let again = client
        .call("wallpaper.yours_remove", json!({"path": kept_dunes}))
        .unwrap();
    assert!(again.is_ok(), "removing it again is done already");
}

#[test]
fn a_tried_picture_of_your_own_joins_yours_only_once_saved() {
    let home = Home::new("yours-try");
    let core = trying_core(&home, "30");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    let lake = picture_of_yours(&home, "lake.png", "lake");
    chosen(&mut client, "wallpaper.try", &lake);
    eventually(SHORT_WAIT, || {
        snap(&socket, "wallpaper")["saved"].is_object()
    });
    assert_eq!(yours_listed(&socket).len(), 1, "the trial shows it");
    assert_eq!(snap(&socket, "wallpaper")["saved"]["yours"], json!([]));
    assert!(!home.settings().contains("yours = "), "{}", home.settings());

    client.call("settings.revert", json!({})).unwrap().unwrap();
    eventually(SHORT_WAIT, || yours_listed(&socket).is_empty());
    assert!(!home.settings().contains("yours = "), "{}", home.settings());

    chosen(&mut client, "wallpaper.try", &lake);
    client.call("settings.save", json!({})).unwrap().unwrap();
    eventually(SHORT_WAIT, || snap(&socket, "wallpaper")["saved"].is_null());
    assert_eq!(
        yours_listed(&socket),
        [(kept_copy_of(&core, &lake), "lake".to_string())]
    );
    assert!(home.settings().contains("yours = "), "{}", home.settings());
}

#[test]
fn at_start_only_the_listed_pictures_of_yours_stay() {
    let home = Home::new("yours-sweep");
    let mut core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let lake = picture_of_yours(&home, "lake.png", "lake");
    chosen(&mut client, "wallpaper.set", &lake);
    let listed = files_in(&yours_dir(&core));
    assert_eq!(listed.len(), 1, "{listed:?}");
    for left_over in ["0000.png", "1700.part"] {
        fs::write(yours_dir(&core).join(left_over), "").unwrap();
    }
    drop(client);
    core.stop();
    core.restart();
    eventually(SHORT_WAIT, || files_in(&yours_dir(&core)) == listed);
}

#[test]
fn an_unreadable_list_of_yours_keeps_every_kept_copy() {
    let home = Home::new("yours-unreadable");
    let mut core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let lake = picture_of_yours(&home, "lake.png", "lake");
    chosen(&mut client, "wallpaper.set", &lake);
    let kept = files_in(&yours_dir(&core));
    assert_eq!(kept.len(), 1, "{kept:?}");
    drop(client);
    core.stop();
    let left_over = core.dir.join("state/mars/wallpaper/0000.jpg");
    fs::write(&left_over, "").unwrap();
    let settings = home.settings();
    let start = settings.find("yours = ").unwrap();
    let end = start + settings[start..].find('\n').unwrap();
    let broken = format!("{}yours = \"lake\"{}", &settings[..start], &settings[end..]);
    fs::write(home.path(".config/mars/settings.toml"), broken).unwrap();
    core.restart();
    eventually(SHORT_WAIT, || !left_over.exists());
    assert_eq!(snap(&core.socket(), "wallpaper")["yours"], json!([]));
    assert_eq!(files_in(&yours_dir(&core)), kept, "the sweep kept them");

    let mut client = core.client(Role::Ctl);
    let dunes = picture_of_yours(&home, "dunes.png", "dunes");
    chosen(&mut client, "wallpaper.set", &dunes);
    assert!(
        home.settings().contains("yours = \"lake\""),
        "a pick leaves the unreadable list as it was: {}",
        home.settings()
    );
    drop(client);
    core.stop();
    fs::write(&left_over, "").unwrap();
    core.restart();
    eventually(SHORT_WAIT, || !left_over.exists());
    let left = files_in(&yours_dir(&core));
    assert!(kept.iter().all(|file| left.contains(file)), "{left:?}");
}

#[test]
fn choosing_what_is_not_a_picture_copies_nothing() {
    let home = Home::new("yours-refused");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let fifo = home.path("pipe.png");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    for refused in [Path::new("/dev/zero"), fifo.as_path()] {
        let answer = client
            .call("wallpaper.set", json!({"path": refused.to_str().unwrap()}))
            .unwrap();
        assert_eq!(answer.unwrap_err().code, "failed", "{}", refused.display());
    }
    assert!(files_in(&yours_dir(&core)).is_empty());
}

#[test]
fn the_wallpaper_effects_are_saved_and_kept_out_of_the_file_while_off() {
    let home = Home::new("effects");
    let core = home.core("wallpaper");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    let effects = || {
        let state = snap(&socket, "wallpaper");
        (state["darken"].clone(), state["blur"].clone())
    };
    assert_eq!(effects(), (json!(0), json!(0)));
    client
        .call("wallpaper.effects", json!({"darken": 35}))
        .unwrap()
        .unwrap();
    assert_eq!(effects(), (json!(35), json!(0)));
    assert!(
        home.settings().contains("darken = 35"),
        "{}",
        home.settings()
    );
    client
        .call("wallpaper.effects", json!({"darken": 0, "blur": 60}))
        .unwrap()
        .unwrap();
    assert_eq!(effects(), (json!(0), json!(60)));
    let settings = home.settings();
    assert!(
        !settings.contains("darken") && settings.contains("blur = 60"),
        "{settings}"
    );
    for wrong in [
        json!({}),
        json!({"blur": true}),
        json!({"blur": 101}),
        json!({"darken": -1}),
        json!({"darken": 3.5}),
    ] {
        let answer = client.call("wallpaper.effects", wrong).unwrap();
        assert_eq!(answer.unwrap_err().code, "bad_request");
    }
}

#[test]
fn a_recoloured_wallpaper_follows_the_scheme_in_one_reload() {
    let home = Home::new("follow");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    set_from_github(&mut client);
    let before = wallpaper_files(&core);
    assert_eq!(
        home.calls_of("mars-theme"),
        1,
        "the settings made no second run"
    );
    client
        .call("theme.set", json!({"accent": "purple"}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 2);
    eventually(SHORT_WAIT, || {
        let after = wallpaper_files(&core);
        after.len() == 2 && after != before
    });
    assert_eq!(home.calls_of("mars-recolour"), 2);
    let recoloured = calls(&home.path("bin"))
        .into_iter()
        .rfind(|call| call.starts_with("mars-recolour"))
        .unwrap();
    assert!(recoloured.contains("#B48EAD,#81A1C1"), "{recoloured}");

    client
        .call("wallpaper.follow", json!({"on": false}))
        .unwrap()
        .unwrap();
    client
        .call("theme.set", json!({"accent": "green"}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || home.calls_of("mars-theme") == 3);
    assert_eq!(home.calls_of("mars-recolour"), 2);
    assert_eq!(snap(&core.socket(), "wallpaper")["follow"], false);
}

fn last_recolour(home: &Home) -> String {
    calls(&home.path("bin"))
        .into_iter()
        .rfind(|call| call.starts_with("mars-recolour"))
        .unwrap()
}

#[test]
fn a_new_strength_recolours_the_kept_original() {
    let home = Home::new("strength");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    set_from_github(&mut client);
    assert_eq!(snap(&core.socket(), "wallpaper")["strength"], 0.85);
    client
        .call("wallpaper.strength", json!({"value": 0.5}))
        .unwrap()
        .unwrap();
    assert_eq!(snap(&core.socket(), "wallpaper")["strength"], 0.5);
    assert!(
        home.settings().contains("strength = 0.5"),
        "{}",
        home.settings()
    );
    eventually(LONG_WAIT, || home.calls_of("mars-recolour") == 2);
    assert!(
        last_recolour(&home).ends_with("--strength 0.5"),
        "{}",
        last_recolour(&home)
    );
    client
        .call("wallpaper.follow", json!({"on": false}))
        .unwrap()
        .unwrap();
    client
        .call("theme.set", json!({"accent": "red"}))
        .unwrap()
        .unwrap();
    client
        .call("wallpaper.strength", json!({"value": 0.4}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || home.calls_of("mars-recolour") == 3);
    let again = last_recolour(&home);
    assert!(
        again.contains("#8FBCBB,#88C0D0") && again.ends_with("--strength 0.4"),
        "not following: the palette it was made for, at the new strength: {again}"
    );
    let wrong = client
        .call("wallpaper.strength", json!({"value": 1.5}))
        .unwrap();
    assert_eq!(wrong.unwrap_err().code, "bad_request");
    let set = client
        .call(
            "wallpaper.set",
            json!({"url": PICTURE_URL, "strength": 0.3}),
        )
        .unwrap();
    assert_eq!(set.unwrap(), json!({}));
    assert!(last_recolour(&home).ends_with("--strength 0.3"));
    assert_eq!(
        home.calls_of("mars-recolour"),
        4,
        "made once, not again by the apply"
    );
}

#[test]
fn a_pick_without_a_strength_never_takes_the_one_of_the_picture_before_it() {
    let home = Home::new("strength-per-picture");
    let core = home.core("theme,wallpaper");
    let mut client = core.client(Role::Ctl);
    let own = home.path("mine.png");
    fs::write(&own, b"\x89PNG\r\n\x1a\nmine").unwrap();
    client
        .call(
            "wallpaper.set",
            json!({"path": own.to_str().unwrap(), "strength": 0.0}),
        )
        .unwrap()
        .unwrap();
    assert!(
        last_recolour(&home).ends_with("--strength 0"),
        "{}",
        last_recolour(&home)
    );
    client
        .call(
            "wallpaper.favourite",
            json!({"scheme": "ember", "url": PICTURE_URL, "on": true}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        scheme_picked(&core, "ember"),
        json!({"wallpaper": "changed"})
    );
    assert!(
        last_recolour(&home).ends_with("--strength 0.85"),
        "a scheme's favourite: {}",
        last_recolour(&home)
    );
    client
        .call("wallpaper.strength", json!({"value": 0.2}))
        .unwrap()
        .unwrap();
    set_from_github(&mut client);
    let shown = snap(&core.socket(), "wallpaper");
    assert_eq!(shown["default_strength"], 0.85);
    assert_eq!(shown["strength"], 0.85, "a set: {shown}");
}

fn bg_of(socket: &Path) -> Value {
    snap(socket, "theme")["colors"]["bg"].clone()
}

#[test]
fn fast_scheme_changes_end_on_the_last_one_asked_for() {
    let home = Home::new("race");
    logging_script(&home.path("bin"), "mars-theme", SLOW_MARS_THEME);
    let core = home.core("theme");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    for (scheme, bg) in [
        ("arctic", "#101820"),
        ("ember", "#201010"),
        ("mars", "#2E3440"),
    ] {
        client
            .call("theme.set", json!({"scheme": scheme}))
            .unwrap()
            .unwrap();
        assert_eq!(bg_of(&socket), bg, "{scheme} shows at once");
    }
    eventually(LONG_WAIT, || {
        let written = fs::read_to_string(home.path(".config/mars/theme/colors.css"));
        written.is_ok_and(|text| text.contains("#2E3440")) && home.calls_of("mars-theme") == 2
    });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        home.calls_of("mars-theme"),
        2,
        "one run, then one for the latest"
    );
    assert_eq!(bg_of(&socket), "#2E3440");
    assert_eq!(snap(&socket, "theme")["scheme"], "mars");
}

#[test]
fn catppuccin_offers_fourteen_accents_without_changing_the_wallpaper_palette() {
    let home = Home::new("accents");
    let core = home.core_over("theme", &home.real_prefix());
    let socket = core.socket();
    eventually(LONG_WAIT, || {
        scheme_ids(&socket).contains(&"catppuccin-mocha".to_string())
    });
    let listing = snap(&socket, "theme.schemes");
    let schemes = listing["schemes"].as_array().unwrap();
    let mut client = core.client(Role::Ctl);
    for (id, flamingo) in [
        ("catppuccin-latte", "#DD7878"),
        ("catppuccin-mocha", "#F2CDCD"),
        ("catppuccin-macchiato", "#F0C6C6"),
        ("catppuccin-frappe", "#EEBEBE"),
    ] {
        let scheme = schemes.iter().find(|scheme| scheme["id"] == id).unwrap();
        let accents = scheme["accents"].as_array().unwrap();
        assert_eq!(accents.len(), 14);
        assert_eq!(
            accents[1],
            json!({"role": "flamingo", "name": "Flamingo", "colour": flamingo})
        );
        let mut colours = BTreeSet::new();
        for accent in accents {
            assert!(colours.insert(accent["colour"].as_str().unwrap()));
            let choice = json!({"scheme": id, "accent": accent["role"]});
            client.call("theme.try", choice).unwrap().unwrap();
            let mut expected = scheme["palette"].clone();
            assert_eq!(expected.as_array().unwrap().len(), 17);
            expected[8] = accent["colour"].clone();
            assert_eq!(snap(&socket, "theme")["palette"], expected, "{id} {accent}");
        }
    }
    let nord = schemes
        .iter()
        .find(|scheme| scheme["id"] == "nord")
        .unwrap();
    assert_eq!(nord["accents"], json!([]));
}

#[test]
fn a_named_accent_follows_only_schemes_that_offer_it() {
    let home = Home::new("accent-switch");
    let core = home.core_over("theme,settings", &home.real_prefix());
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    settings_opened(&mut client, &socket);
    let mocha = json!({"scheme": "catppuccin-mocha", "accent": "flamingo"});
    client.call("theme.try", mocha).unwrap().unwrap();
    client.call("settings.save", json!({})).unwrap().unwrap();
    let saved = home.settings();
    assert!(saved.contains("accent = \"flamingo\""));
    client
        .call("theme.try", json!({"scheme": "catppuccin-frappe"}))
        .unwrap()
        .unwrap();
    let theme = snap(&socket, "theme");
    assert_eq!(theme["accent"], "flamingo");
    assert_eq!(theme["palette"][8], "#EEBEBE");
    assert_eq!(theme["saved"]["palette"][8], "#F2CDCD");
    client
        .call("theme.try", json!({"scheme": "nord"}))
        .unwrap()
        .unwrap();
    let nord = snap(&socket, "theme");
    assert_eq!(nord["accent"], "");
    assert_eq!(nord["palette"][8], "#88C0D0");
    let refused = client
        .call("theme.try", json!({"accent": "flamingo"}))
        .unwrap();
    assert_eq!(refused.unwrap_err().code, "bad_request");
    assert_eq!(home.settings(), saved);
    client.call("settings.revert", json!({})).unwrap().unwrap();
    assert_eq!(snap(&socket, "theme")["palette"][8], "#F2CDCD");
    client
        .call("theme.set", json!({"scheme": "nord"}))
        .unwrap()
        .unwrap();
    assert!(!home.settings().contains("accent"));
}

#[test]
fn setting_a_scheme_checks_saved_and_tried_accents_separately() {
    let home = Home::new("accent-save");
    let core = home.core_over("theme", &home.real_prefix());
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.set", json!({"scheme": "nord", "accent": "green"}))
        .unwrap()
        .unwrap();
    let saved = home.settings();
    client
        .call(
            "theme.try",
            json!({"scheme": "catppuccin-mocha", "accent": "pink"}),
        )
        .unwrap()
        .unwrap();
    let refused = client
        .call("theme.set", json!({"accent": "flamingo"}))
        .unwrap();
    assert_eq!(refused.unwrap_err().code, "bad_request");
    assert_eq!(home.settings(), saved);
    assert_eq!(snap(&socket, "theme")["accent"], "pink");
    client
        .call("theme.set", json!({"scheme": "mars"}))
        .unwrap()
        .unwrap();
    let theme = snap(&socket, "theme");
    assert_eq!(theme["saved"]["accent"], "green");
    assert_eq!(theme["accent"], "");
}

#[test]
fn the_colours_shown_at_once_are_the_ones_mars_theme_writes() {
    let home = Home::new("render");
    let real = Path::new(REAL_REPO).join("mars/.local/share/mars/bin/mars-theme");
    let render = format!("exec python3 -I {} render > /dev/null", real.display());
    logging_script(&home.path("bin"), "mars-theme", &render);
    let core = home.core_over("theme", &home.real_prefix());
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    for choice in [
        json!({"scheme": "dracula", "accent": "green"}),
        json!({"scheme": "catppuccin-latte", "accent": "flamingo"}),
        json!({"scheme": "catppuccin-mocha", "accent": "flamingo"}),
        json!({"scheme": "catppuccin-mocha", "accent": ""}),
    ] {
        let runs = home.calls_of("mars-theme");
        client.call("theme.set", choice.clone()).unwrap().unwrap();
        let shown = snap(&socket, "theme");
        let light = choice["scheme"] == "catppuccin-latte";
        assert_eq!(shown["dark"], !light);
        if choice["accent"] == "flamingo" {
            let flamingo = if light { "#DD7878" } else { "#F2CDCD" };
            assert_eq!(shown["colors"]["accent"], flamingo);
            assert_eq!(shown["colors"]["terminal_6"], flamingo);
        }
        eventually(LONG_WAIT, || home.calls_of("mars-theme") == runs + 1);
        let accent = format!("{};", shown["colors"]["accent"].as_str().unwrap());
        eventually(LONG_WAIT, || {
            fs::read_to_string(home.path(".config/mars/theme/colors.css")).is_ok_and(|text| {
                text.lines().any(|line| {
                    line.split_whitespace()
                        .eq(["@define-color", "accent", &accent])
                })
            })
        });
        std::thread::sleep(Duration::from_millis(300));
        let appearance = if light { "light" } else { "dark" };
        let zed = fs::read_to_string(home.path(".config/zed/themes/mars.json")).unwrap();
        let zed: Value = serde_json::from_str(&zed).unwrap();
        assert_eq!(zed["themes"][0]["appearance"], appearance);
        let code =
            fs::read_to_string(home.path(".vscode/extensions/local_mars.mars-theme/package.json"))
                .unwrap();
        let code: Value = serde_json::from_str(&code).unwrap();
        assert_eq!(
            code["contributes"]["themes"][0]["uiTheme"],
            if light { "vs" } else { "vs-dark" }
        );
        assert_eq!(
            snap(&socket, "theme"),
            shown,
            "{choice}: nothing changed after mars-theme"
        );
    }
}

const NORDIC_PICTURE_URL: &str =
    "https://raw.githubusercontent.com/linuxdotexe/nordic-wallpapers/HEAD/abstract/a_lake.png";
const OUTSIDE_PICTURE_URL: &str = "https://raw.githubusercontent.com/bob/mine/HEAD/a_hill.png";
const PICTURE_SHA: &str = "5df764a0ed49593422012eb70da1d7cf5d4fa198";
const CHANGED_PICTURE_SHA: &str = "77aa64a0ed49593422012eb70da1d7cf5d4fa198";
const MADE_AHEAD_URL: &str = "https://raw.githubusercontent.com/marsian83/mars-wallpaper-thumbs/main/thumbs/5d/5df764a0ed49593422012eb70da1d7cf5d4fa198.jpg";
const CHANGED_MADE_AHEAD_URL: &str = "https://raw.githubusercontent.com/marsian83/mars-wallpaper-thumbs/main/thumbs/77/77aa64a0ed49593422012eb70da1d7cf5d4fa198.jpg";

const OUTSIDE_TREES_URL: &str = "https://api.github.com/repos/bob/mine/git/trees/HEAD?recursive=1";

fn one_picture_tree(path: &str, sha: &str) -> String {
    json!({
        "sha": "6bf4d733ebf2b484a37c17d742eb47e5139e6a14",
        "truncated": false,
        "tree": [{"path": path, "type": "blob", "sha": sha, "size": 50_000}],
    })
    .to_string()
}

fn nordic_listed(home: &Home, client: &mut Client, sha: &str) {
    recorded(
        home,
        NORDIC_TREES_URL,
        &one_picture_tree("abstract/a_lake.png", sha),
    );
    catalog_of(client, "linuxdotexe/nordic-wallpapers");
}

fn schemes_listed(core: &Core) {
    eventually(LONG_WAIT, || {
        scheme_ids(&core.socket()).contains(&"mars".to_string())
    });
}

fn thumbnails_core(home: &Home) -> Core {
    let core = home.core("theme,wallpaper");
    schemes_listed(&core);
    core
}

fn thumb_of(client: &mut Client, args: Value) -> PathBuf {
    let made = client.call("wallpaper.thumb", args).unwrap().unwrap();
    PathBuf::from(made["path"].as_str().unwrap())
}

fn fetched_urls(home: &Home) -> Vec<String> {
    calls(&home.path("bin"))
        .iter()
        .filter(|call| call.starts_with("curl "))
        .map(|call| call.rsplit(' ').next().unwrap().to_string())
        .collect()
}

fn covering_calls(home: &Home) -> Vec<String> {
    calls(&home.path("bin"))
        .into_iter()
        .filter(|call| call.starts_with("mars-recolour "))
        .collect()
}

fn thumb_file(url: &str, blob_sha: &str) -> String {
    format!("{}-{blob_sha}.jpg", sha1_hex(url))
}

fn thumb_files(core: &Core) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(core.dir.join("cache/mars/wallpapers/thumbs"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn without_a_listing_a_thumbnail_is_shrunk_from_the_whole_picture_once_and_kept() {
    let home = Home::new("thumbs");
    let core = thumbnails_core(&home);
    let mut client = core.client(Role::Ctl);
    let path = thumb_of(&mut client, json!({"url": NORDIC_PICTURE_URL}));
    assert!(path.is_file());
    assert_eq!(
        path.parent().unwrap(),
        core.dir.join("cache/mars/wallpapers/thumbs")
    );
    assert_eq!(path.extension(), Some("jpg".as_ref()));
    assert_eq!(fetched_urls(&home), [NORDIC_PICTURE_URL]);
    let covering = covering_calls(&home);
    assert_eq!(covering.len(), 1, "{covering:?}");
    assert!(covering[0].ends_with("--cover 480x300"), "{}", covering[0]);
    let again = thumb_of(&mut client, json!({"url": NORDIC_PICTURE_URL}));
    assert_eq!(again, path);
    assert_eq!(fetched_urls(&home).len(), 1);
    assert_eq!(covering_calls(&home).len(), 1);
    assert_eq!(thumb_files(&core).len(), 1, "only the thumbnail stays");
    let bad = client
        .call("wallpaper.thumb", json!({"url": "file:///etc/passwd"}))
        .unwrap();
    assert_eq!(bad.unwrap_err().code, "bad_request");
}

#[test]
fn a_shipped_picture_is_shrunk_from_disk_for_its_thumbnail_once() {
    let home = Home::new("shipped-thumb");
    shipping_scheme_added(&home);
    let core = thumbnails_core(&home);
    let mut client = core.client(Role::Ctl);
    let path = thumb_of(&mut client, json!({"scheme": "shipping"}));
    assert!(path.is_file());
    assert!(fetched_urls(&home).is_empty(), "nothing downloaded");
    let covering = covering_calls(&home);
    assert_eq!(covering.len(), 1, "{covering:?}");
    assert!(
        covering[0].contains("alice/walls/sky.jpg"),
        "{}",
        covering[0]
    );
    assert!(covering[0].ends_with("--cover 480x300"), "{}", covering[0]);
    assert_eq!(thumb_of(&mut client, json!({"scheme": "shipping"})), path);
    assert_eq!(covering_calls(&home).len(), 1);
    let none = client
        .call("wallpaper.thumb", json!({"scheme": "mars"}))
        .unwrap();
    assert_eq!(none.unwrap_err().code, "not_found");
    let outside = client
        .call("wallpaper.thumb", json!({"scheme": "../mars"}))
        .unwrap();
    assert_eq!(outside.unwrap_err().code, "bad_request");
}

#[test]
fn a_listed_default_collections_picture_takes_the_thumbnail_made_ahead_for_its_sha() {
    let home = Home::new("made-ahead");
    let core = thumbnails_core(&home);
    let mut client = core.client(Role::Ctl);
    nordic_listed(&home, &mut client, PICTURE_SHA);
    let asked_as_a_favourite = json!({"url": NORDIC_PICTURE_URL});
    let path = thumb_of(&mut client, asked_as_a_favourite.clone());
    assert!(path.is_file());
    assert_eq!(
        path.file_name().unwrap().to_str(),
        Some(thumb_file(NORDIC_PICTURE_URL, PICTURE_SHA).as_str())
    );
    assert_eq!(fetched_urls(&home), [MADE_AHEAD_URL]);
    assert_eq!(home.calls_of("mars-recolour"), 0);
    assert_eq!(thumb_of(&mut client, asked_as_a_favourite.clone()), path);
    assert_eq!(fetched_urls(&home).len(), 1);
    listing_aged_past_its_hour(&core, "linuxdotexe__nordic-wallpapers.json");
    nordic_listed(&home, &mut client, CHANGED_PICTURE_SHA);
    let changed = thumb_of(&mut client, asked_as_a_favourite);
    assert_ne!(
        changed, path,
        "a picture changed upstream gets a new thumbnail as soon as its repo is listed again"
    );
    assert_eq!(
        fetched_urls(&home),
        [MADE_AHEAD_URL, CHANGED_MADE_AHEAD_URL]
    );
}

#[test]
fn without_a_made_ahead_thumbnail_the_whole_picture_is_shrunk() {
    let home = Home::new("made-ahead-missing");
    logging_script(
        &home.path("bin"),
        "curl",
        "case \"$*\" in *mars-wallpaper-thumbs*) printf 404; exit 0;; esac\nwhile [ $# -gt 1 ]; do [ \"$1\" = -o ] && out=$2; shift; done\nprintf '\\211PNG\\r\\n\\032\\npicture' > \"$out\"\nprintf 200",
    );
    let core = thumbnails_core(&home);
    let mut client = core.client(Role::Ctl);
    nordic_listed(&home, &mut client, PICTURE_SHA);
    let path = thumb_of(&mut client, json!({"url": NORDIC_PICTURE_URL}));
    assert!(path.is_file());
    assert_eq!(fetched_urls(&home), [MADE_AHEAD_URL, NORDIC_PICTURE_URL]);
    let covering = covering_calls(&home);
    assert_eq!(covering.len(), 1, "{covering:?}");
    assert!(covering[0].ends_with("--cover 480x300"), "{}", covering[0]);
    assert_eq!(
        thumb_files(&core),
        [thumb_file(NORDIC_PICTURE_URL, PICTURE_SHA)]
    );
}

#[test]
fn a_picture_outside_the_default_collections_never_asks_for_a_made_ahead_thumbnail() {
    let home = Home::new("made-ahead-outside");
    let core = thumbnails_core(&home);
    let mut client = core.client(Role::Ctl);
    recorded(
        &home,
        OUTSIDE_TREES_URL,
        &one_picture_tree("a_hill.png", PICTURE_SHA),
    );
    catalog_of(&mut client, "bob/mine");
    let path = thumb_of(&mut client, json!({"url": OUTSIDE_PICTURE_URL}));
    assert!(path.is_file());
    assert_eq!(fetched_urls(&home), [OUTSIDE_PICTURE_URL]);
    assert_eq!(home.calls_of("mars-recolour"), 1);
    assert_eq!(
        thumb_files(&core),
        [thumb_file(OUTSIDE_PICTURE_URL, PICTURE_SHA)]
    );
}

fn subscribed(core: &Core) -> Client {
    let mut events = core.client(Role::Ctl);
    events.sub(&["settings.events"]).unwrap().unwrap();
    events
}

fn next_event(events: &mut Client) -> String {
    let msg = until(events, LONG_WAIT, |msg| matches!(msg, FromCore::Ev { .. }));
    match msg {
        FromCore::Ev { channel, ev, .. } if channel == "settings.events" => ev.to_string(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_settings_window_starts_once_then_is_raised_and_closed() {
    let home = Home::new("window");
    let core = home.core("settings");
    let mut events = subscribed(&core);
    let door = UnixDatagram::unbound().unwrap();
    door.send_to(b"open\0settings", core.front()).unwrap();
    eventually(SHORT_WAIT, || home.calls_of("mars-ui") == 1);
    let started = calls(&home.path("bin"))[0].clone();
    let socket = core.socket();
    assert_eq!(
        started,
        format!(
            "mars-ui --app settings --profile dev --socket {}",
            socket.display()
        )
    );
    door.send_to(b"open\0settings", core.front()).unwrap();
    assert_eq!(next_event(&mut events), "settings.raise");
    door.send_to(b"toggle\0settings", core.front()).unwrap();
    assert_eq!(
        next_event(&mut events),
        "settings.raise",
        "not focused: raised"
    );
    let mut client = core.client(Role::Ctl);
    client.call("settings.close", json!({})).unwrap().unwrap();
    assert_eq!(next_event(&mut events), "settings.close");
    assert_eq!(home.calls_of("mars-ui"), 1);
}

#[test]
fn a_settings_window_from_before_a_restart_is_found_by_its_lock() {
    let home = Home::new("lock");
    let core = home.core("settings");
    let lock = core.dir.join("settings.pid");
    let mut window = std::process::Command::new("sh")
        .args(["-c", LOCKING_MARS_UI, "mars-ui"])
        .args(["--app", "settings", "--profile", "dev", "--socket"])
        .arg(core.socket())
        .spawn()
        .unwrap();
    eventually(SHORT_WAIT, || {
        fs::read_to_string(&lock).is_ok_and(|pid| pid.trim() == window.id().to_string())
    });
    let mut events = subscribed(&core);
    let mut client = core.client(Role::Ctl);
    client.call("settings.open", json!({})).unwrap().unwrap();
    assert_eq!(next_event(&mut events), "settings.raise");
    assert_eq!(home.calls_of("mars-ui"), 0);
    window.wait().unwrap();
    let reply: Value = client.call("settings.close", json!({})).unwrap().unwrap();
    assert_eq!(reply, json!({}));
    client.call("settings.open", json!({})).unwrap().unwrap();
    eventually(SHORT_WAIT, || home.calls_of("mars-ui") == 1);
}

const BROWSER_RECORDING_MARS_THEME: &str = r#"follows=$(sed -n 's/^follow_theme = //p' "$MARS_THEME_SETTINGS")
echo "${follows:-true}" >> "$(dirname "$0")/browser""#;

fn applied_browser(home: &Home) -> Vec<String> {
    fs::read_to_string(home.path("bin/browser"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn last_applied_browser(home: &Home) -> Option<String> {
    applied_browser(home).pop()
}

fn browser_switches(socket: &Path) -> Value {
    let browser = snap(socket, "apps")["browser"].clone();
    json!([
        browser["follow_theme"],
        browser["translucent"],
        browser["sites"]["on"]
    ])
}

#[test]
fn the_browser_switches_write_their_table_and_apply() {
    let home = Home::new("browser");
    logging_script(&home.path("bin"), "zen-browser", "exit 0");
    logging_script(
        &home.path("bin"),
        "mars-theme",
        BROWSER_RECORDING_MARS_THEME,
    );
    let core = home.core("theme,apps");
    let socket = core.socket();
    eventually(SHORT_WAIT, || {
        snap(&socket, "apps")["browser"]["installed"] == json!(true)
    });
    assert_eq!(browser_switches(&socket), json!([true, true, true]));
    let mut client = core.client(Role::Ctl);
    let done = client
        .call("apps.browser", json!({"follow_theme": false}))
        .unwrap();
    assert_eq!(done.unwrap(), json!({}));
    assert_eq!(
        browser_switches(&socket),
        json!([false, false, false]),
        "translucent and sites count as off while the theme isn't followed"
    );
    assert!(
        home.settings()
            .contains("[browser]\nfollow_theme = false\n"),
        "{}",
        home.settings()
    );
    eventually(LONG_WAIT, || {
        last_applied_browser(&home).as_deref() == Some("false")
    });
    client
        .call(
            "apps.browser",
            json!({"follow_theme": true, "translucent": false}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(browser_switches(&socket), json!([true, false, true]));
    eventually(LONG_WAIT, || {
        last_applied_browser(&home).as_deref() == Some("true")
    });
    for args in [json!({}), json!({"translucent": "yes"})] {
        let refused = client.call("apps.browser", args).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
    }
}

#[test]
fn the_theme_apps_switch_writes_its_table_and_applies() {
    let home = Home::new("theme-apps");
    logging_script(
        &home.path("bin"),
        "mars-theme",
        BROWSER_RECORDING_MARS_THEME,
    );
    let core = home.core("theme,apps");
    let socket = core.socket();
    eventually(SHORT_WAIT, || {
        snap(&socket, "apps")["theme_apps"] == json!(true)
    });
    let mut client = core.client(Role::Ctl);
    for args in [json!({}), json!({"on": "yes"})] {
        let refused = client.call("apps.theme_apps", args).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
    }
    let done = client
        .call("apps.theme_apps", json!({"on": false}))
        .unwrap();
    assert_eq!(done.unwrap(), json!({}));
    let shown = snap(&socket, "apps");
    assert_eq!(shown["theme_apps"], json!(false));
    assert_eq!(shown["browser"]["follow_theme"], json!(true));
    assert!(
        home.settings().contains("[apps]\nfollow_theme = false\n"),
        "{}",
        home.settings()
    );
    eventually(LONG_WAIT, || {
        last_applied_browser(&home).as_deref() == Some("false")
    });
    client
        .call("apps.theme_apps", json!({"on": true}))
        .unwrap()
        .unwrap();
    assert_eq!(snap(&socket, "apps")["theme_apps"], json!(true));
    eventually(LONG_WAIT, || {
        last_applied_browser(&home).as_deref() == Some("true")
    });
}

#[test]
fn the_icon_color_is_kept_only_while_it_is_tinted() {
    let home = Home::new("icon-color");
    let core = home.core("theme,apps");
    let socket = core.socket();
    eventually(SHORT_WAIT, || {
        snap(&socket, "apps")["icon_color"] == json!("original")
    });
    let mut client = core.client(Role::Ctl);
    for args in [json!({}), json!({"color": "neon"})] {
        let refused = client.call("apps.icon_color", args).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
    }
    let mut pick = |color: &str| {
        let done = client
            .call("apps.icon_color", json!({"color": color}))
            .unwrap();
        assert_eq!(done.unwrap(), json!({}));
        assert_eq!(snap(&socket, "apps")["icon_color"], json!(color));
    };
    pick("tinted");
    assert!(
        home.settings()
            .contains("[apps]\nicon_color = \"tinted\"\n"),
        "{}",
        home.settings()
    );
    pick("original");
    assert!(
        !home.settings().contains("icon_color"),
        "{}",
        home.settings()
    );
}

#[test]
fn tinted_icons_are_fetched_once_tinted_is_on() {
    let home = Home::new("tinted-icons");
    let icons =
        r#"{"version":1,"icons":[{"ids":["alice"],"paths":[{"d":"M0 0z","evenodd":false}]}]}"#;
    recorded(&home, TINTED_ICONS_URL, icons);
    let core = home.core("theme,apps");
    let socket = core.socket();
    let folder = core.dir.join(TINTED_ICONS);
    eventually(SHORT_WAIT, || {
        snap(&socket, "apps")["tinted_icons"] == json!("")
    });
    let mut client = core.client(Role::Ctl);
    let mut pick = |color: &str| {
        client
            .call("apps.icon_color", json!({"color": color}))
            .unwrap()
            .unwrap();
    };
    let shown = || PathBuf::from(snap(&socket, "apps")["tinted_icons"].as_str().unwrap());
    let kept = || fs::read_dir(&folder).unwrap().count();
    assert!(!folder.exists());
    pick("tinted");
    eventually(SHORT_WAIT, || shown().is_file());
    let first = shown();
    assert_eq!(fs::read_to_string(&first).unwrap(), icons);

    pick("original");
    eventually(SHORT_WAIT, || shown() == Path::new(""));
    let newer = icons.replace("alice", "bob");
    recorded(&home, TINTED_ICONS_URL, &newer);
    pick("tinted");
    eventually(SHORT_WAIT, || shown() == first);

    pick("original");
    let eight_days_ago = SystemTime::now() - Duration::from_hours(8 * 24);
    fs::File::options()
        .write(true)
        .open(&first)
        .unwrap()
        .set_modified(eight_days_ago)
        .unwrap();
    pick("tinted");
    eventually(SHORT_WAIT, || {
        fs::read_to_string(shown()).is_ok_and(|text| text == newer)
    });
    assert_eq!(kept(), 1);
}

#[test]
fn a_kept_set_of_tinted_icons_stays_while_the_fetch_fails() {
    let home = Home::new("tinted-icons-offline");
    refused(&home, TINTED_ICONS_URL);
    let core = home.core("theme,apps");
    let socket = core.socket();
    let folder = core.dir.join(TINTED_ICONS);
    fs::create_dir_all(&folder).unwrap();
    let kept = folder.join("1.json");
    fs::write(&kept, "{}").unwrap();
    fs::File::open(&kept)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH)
        .unwrap();
    let mut client = core.client(Role::Ctl);
    client
        .call("apps.icon_color", json!({"color": "tinted"}))
        .unwrap()
        .unwrap();
    eventually(SHORT_WAIT, || {
        snap(&socket, "apps")["tinted_icons"] == json!(kept)
    });
}

const SITES_RECORDING_MARS_THEME: &str = r#"switches=$(grep -E '^(sites|youtube) = ' "$MARS_THEME_SETTINGS" | tr '\n' ' ')
echo "$switches" >> "$(dirname "$0")/browser""#;

fn sites_shown(socket: &Path) -> Value {
    snap(socket, "apps")["browser"]["sites"].clone()
}

fn home_with_sites(name: &str) -> Home {
    let home = Home::new(name);
    let sites = home.path("prefix/share/mars/theme/browser-sites");
    fs::create_dir_all(&sites).unwrap();
    for file in [
        "YouTube.css",
        "Example.css",
        "youtube-slots",
        "LICENSE.example",
    ] {
        fs::write(sites.join(file), "").unwrap();
    }
    logging_script(&home.path("bin"), "mars-theme", SITES_RECORDING_MARS_THEME);
    home
}

#[test]
fn the_site_switches_list_the_repos_sites_and_write_their_table() {
    let home = home_with_sites("browser-sites");
    let core = home.core("theme,apps");
    let socket = core.socket();
    eventually(SHORT_WAIT, || {
        sites_shown(&socket)
            == json!({"on": true, "list": [
                {"id": "example", "name": "Example", "on": true},
                {"id": "youtube", "name": "YouTube", "on": true},
            ]})
    });
    let mut client = core.client(Role::Ctl);
    client
        .call(
            "apps.browser",
            json!({"site": {"id": "youtube", "on": false}}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(sites_shown(&socket)["list"][1]["on"], json!(false));
    assert!(
        home.settings()
            .contains("[browser.site]\nyoutube = false\n"),
        "{}",
        home.settings()
    );
    eventually(LONG_WAIT, || {
        last_applied_browser(&home).as_deref() == Some("youtube = false ")
    });
    client
        .call("apps.browser", json!({"sites": false}))
        .unwrap()
        .unwrap();
    assert_eq!(
        sites_shown(&socket),
        json!({"on": false, "list": [
            {"id": "example", "name": "Example", "on": true},
            {"id": "youtube", "name": "YouTube", "on": false},
        ]}),
        "a site keeps its own switch while all sites are off"
    );
    eventually(LONG_WAIT, || {
        last_applied_browser(&home).as_deref() == Some("sites = false youtube = false ")
    });
}

#[test]
fn a_site_file_added_shows_and_an_unknown_site_writes_nothing() {
    let home = home_with_sites("browser-sites-refused");
    let core = home.core("theme,apps");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    client
        .call("apps.browser", json!({"sites": false}))
        .unwrap()
        .unwrap();
    let before = home.settings();
    let refused = client
        .call(
            "apps.browser",
            json!({"sites": true, "site": {"id": "vimeo", "on": true}}),
        )
        .unwrap();
    assert_eq!(refused.unwrap_err().code, "not_found");
    assert_eq!(home.settings(), before, "a refused change writes nothing");
    for args in [
        json!({"site": {"id": "youtube"}}),
        json!({"site": "youtube"}),
        json!({"sites": "yes"}),
    ] {
        let refused = client.call("apps.browser", args).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
    }
    fs::write(
        home.path("prefix/share/mars/theme/browser-sites/Wiki.css"),
        "",
    )
    .unwrap();
    eventually(SHORT_WAIT, || {
        sites_shown(&socket)["list"][1] == json!({"id": "wiki", "name": "Wiki", "on": true})
    });
}

#[test]
fn a_browser_switch_during_a_trial_is_applied_and_outlives_it() {
    let home = Home::new("browser-trial");
    logging_script(
        &home.path("bin"),
        "mars-theme",
        BROWSER_RECORDING_MARS_THEME,
    );
    let core = home.core("theme,settings,apps");
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.try", json!({"scheme": "arctic"}))
        .unwrap()
        .unwrap();
    assert!(core.dir.join("trial-settings.toml").exists());
    client
        .call("apps.browser", json!({"follow_theme": false}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || {
        last_applied_browser(&home).as_deref() == Some("false")
    });
    let before_revert = applied_browser(&home).len();
    client.call("settings.revert", json!({})).unwrap().unwrap();
    assert!(!core.dir.join("trial-settings.toml").exists());
    assert!(
        home.settings().contains("follow_theme = false"),
        "{}",
        home.settings()
    );
    eventually(LONG_WAIT, || applied_browser(&home).len() > before_revert);
    assert_eq!(last_applied_browser(&home).as_deref(), Some("false"));
}

fn text_size(socket: &Path) -> (Value, Value) {
    let size = snap(socket, "fonts")["size"].clone();
    (size["factor"].clone(), size["shown"].clone())
}

fn held_settings_window(home: &Home) -> PathBuf {
    let hold = home.path("bin/hold");
    fs::write(&hold, "").unwrap();
    let body = format!("while [ -e {} ]; do sleep 0.02; done", hold.display());
    logging_script(&home.path("bin"), "mars-ui", &body);
    hold
}

fn settings_opened(client: &mut Client, socket: &Path) {
    client.call("settings.open", json!({})).unwrap().unwrap();
    eventually(SHORT_WAIT, || {
        snap(socket, "settings.window")["open"] == true
    });
}

#[test]
fn text_size_is_saved_at_once_and_a_preview_only_changes_what_is_shown() {
    let home = Home::new("text-size");
    fs::write(
        home.path(".config/mars/settings.toml"),
        "[theme]\nscheme = \"mars\" # mine\n\n[fonts.text]\nid = \"inter\"\nfamily = \"Inter\"\n",
    )
    .unwrap();
    let _hold = held_settings_window(&home);
    let core = home.core("fonts,theme,settings");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    let fonts = snap(&socket, "fonts");
    assert_eq!(text_size(&socket), (json!(1.0), json!(1.0)));
    let refused = client
        .call("fonts.size.preview", json!({"factor": 1.5}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "unavailable");
    assert_eq!(text_size(&socket), (json!(1.0), json!(1.0)));
    settings_opened(&mut client, &socket);
    assert_eq!(fonts["size"]["steps"].as_array().unwrap().len(), 5);
    assert_eq!(
        fonts["size"]["steps"][2],
        json!({"factor": 1.15, "name": "Large"})
    );
    for args in [json!({"factor": 1.2}), json!({}), json!({"factor": "1.3"})] {
        for verb in ["fonts.size", "fonts.size.preview"] {
            let refused = client.call(verb, args.clone()).unwrap().unwrap_err();
            assert_eq!(refused.code, "bad_request", "{verb} {args}");
        }
    }
    client
        .call("fonts.size.preview", json!({"factor": 1.5}))
        .unwrap()
        .unwrap();
    assert_eq!(text_size(&socket), (json!(1.0), json!(1.5)));
    assert!(!home.settings().contains("size"), "{}", home.settings());
    client
        .call("fonts.size", json!({"factor": 1.3}))
        .unwrap()
        .unwrap();
    assert_eq!(text_size(&socket), (json!(1.3), json!(1.3)));
    let settings = home.settings();
    assert!(settings.contains("size = 1.3"), "{settings}");
    assert!(settings.contains("scheme = \"mars\" # mine"), "{settings}");
    assert_eq!(snap(&socket, "fonts")["text"]["family"], "Inter");
    eventually(SHORT_WAIT, || home.calls_of("mars-theme") == 1);
    client
        .call("fonts.size", json!({"factor": 1}))
        .unwrap()
        .unwrap();
    assert_eq!(text_size(&socket), (json!(1.0), json!(1.0)));
    assert!(!home.settings().contains("size"), "{}", home.settings());
    eventually(SHORT_WAIT, || home.calls_of("mars-theme") == 2);
}

#[test]
fn a_text_size_preview_ends_with_a_failed_save_or_the_settings_window() {
    let home = Home::new("text-size-window");
    let hold = held_settings_window(&home);
    fs::write(
        home.path(".config/mars/settings.toml"),
        "[fonts]\nsize = 1.15\n",
    )
    .unwrap();
    let core = home.core("fonts,settings");
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    assert_eq!(text_size(&socket), (json!(1.15), json!(1.15)));
    settings_opened(&mut client, &socket);
    client
        .call("fonts.size.preview", json!({"factor": 0.9}))
        .unwrap()
        .unwrap();
    assert_eq!(text_size(&socket), (json!(1.15), json!(0.9)));
    let refused = client
        .call("fonts.size", json!({"factor": 1.2}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_eq!(text_size(&socket), (json!(1.15), json!(1.15)));
    client
        .call("fonts.size.preview", json!({"factor": 0.9}))
        .unwrap()
        .unwrap();
    assert_eq!(text_size(&socket), (json!(1.15), json!(0.9)));
    fs::remove_file(hold).unwrap();
    eventually(LONG_WAIT, || {
        text_size(&socket) == (json!(1.15), json!(1.15))
    });
    assert_eq!(home.calls_of("mars-theme"), 0);
}

#[test]
fn a_dev_core_never_saves_text_size_nor_previews_it_without_a_window() {
    let home = Home::new("text-size-dev");
    let core = Core::start_with(
        &["--modules", "fonts", "--observe"],
        &[
            ("MARS_PREFIX", home.path("prefix").to_str().unwrap()),
            ("XDG_CONFIG_HOME", home.path(".config").to_str().unwrap()),
            ("XDG_DATA_HOME", home.path("data").to_str().unwrap()),
            ("HOME", home.root.to_str().unwrap()),
        ],
    );
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    let refused = client
        .call("fonts.size", json!({"factor": 1.5}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "denied");
    let refused = client
        .call("fonts.size.preview", json!({"factor": 1.5}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "unavailable");
    assert_eq!(text_size(&socket), (json!(1.0), json!(1.0)));
    assert!(home.settings().is_empty(), "{}", home.settings());
}

#[test]
fn mars_theme_sets_gtks_text_scaling_factor_only_when_it_differs() {
    let home = Home::new("text-size-gtk");
    let bin = home.path("bin");
    fs::write(bin.join("factor"), "1.0\n").unwrap();
    logging_script(
        &bin,
        "gsettings",
        "case \"$1 $3\" in\n\"get text-scaling-factor\") cat \"$(dirname \"$0\")/factor\";;\n\"get gtk-theme\") echo \"'adw-gtk3-dark'\";;\nget*) echo \"'Geist 11'\";;\nesac",
    );
    fs::write(
        home.path(".config/mars/settings.toml"),
        "[fonts]\nsize = 1.3\n",
    )
    .unwrap();
    let real = Path::new(REAL_REPO).join("mars/.local/share/mars/bin/mars-theme");
    let gsettings = || {
        let path = format!("{}:/usr/bin:/bin", bin.display());
        let status = std::process::Command::new("python3")
            .args(["-I", real.to_str().unwrap(), "gsettings"])
            .env("HOME", &home.root)
            .env("MARS_PREFIX", home.real_prefix())
            .env("PATH", path)
            .env_remove("MARS_THEME_SETTINGS")
            .status()
            .unwrap();
        assert!(status.success());
        calls(&bin)
            .into_iter()
            .filter(|call| call.starts_with("gsettings set") && call.contains("text-scaling"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        gsettings(),
        ["gsettings set org.gnome.desktop.interface text-scaling-factor 1.3"]
    );
    fs::write(bin.join("factor"), "1.3\n").unwrap();
    assert_eq!(gsettings().len(), 1, "already 1.3: no second write");
    fs::write(
        home.path(".config/mars/settings.toml"),
        "[fonts]\nsize = 1.2\n",
    )
    .unwrap();
    assert_eq!(
        gsettings().last().map(String::as_str),
        Some("gsettings set org.gnome.desktop.interface text-scaling-factor 1.0"),
        "a size that isn't a stop is 1"
    );
    fs::write(bin.join("factor"), "1.25\n").unwrap();
    fs::write(home.path(".config/mars/settings.toml"), "[fonts]\n").unwrap();
    assert_eq!(
        gsettings().len(),
        2,
        "no size: a factor set elsewhere stays"
    );
    fs::write(bin.join("factor"), "1.5\n").unwrap();
    assert_eq!(
        gsettings()[2..],
        ["gsettings set org.gnome.desktop.interface text-scaling-factor 1.0"],
        "no size: one of Mars's own stops goes back to 1"
    );
}
