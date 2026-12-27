#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::PathBuf;
use std::process;

use common::hyprland::{Hyprland, done_or_unheard};
use common::{Core, SHORT_WAIT, eventually, snap};
use mars_core_proto::Role;
use serde_json::{Value, json};

const OWN_CHOICES: &str = "[windows]\nspacing = \"roomy\"\nglass = \"custom\"\nglass_focused = 70\n\
                           glass_others = 60\npanel_glass = \"frosted\"\npanel_edge = 100\n";
const GLASS_PRESETS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../hypr/.config/hypr/glass-presets.toml"
);
const CHOICES_RUN_AGAIN: &str = "eval mars_run_again([[window-choices.lua]])";

struct Desktop {
    folder: PathBuf,
    hyprland: Hyprland,
    core: Core,
}

impl Desktop {
    fn with_settings(name: &str, settings: &str) -> Desktop {
        let folder = format!("mars-core-reduce-transparency-{}-{name}", process::id());
        let folder = common::scratch().join(folder);
        common::remove_dir_if_present(&folder);
        fs::create_dir_all(folder.join("mars")).unwrap();
        fs::write(folder.join("mars/settings.toml"), settings).unwrap();
        let shipped = folder.join("prefix/share/mars/hypr");
        fs::create_dir_all(&shipped).unwrap();
        fs::copy(GLASS_PRESETS, shipped.join("glass-presets.toml")).unwrap();
        let hyprland = Hyprland::answering_ok(&folder.join("run"));
        let prefix = folder.join("prefix");
        let config = [
            ("XDG_CONFIG_HOME", folder.to_str().unwrap()),
            ("MARS_PREFIX", prefix.to_str().unwrap()),
            ("MARS_SYSROOT", folder.to_str().unwrap()),
        ];
        let core = Core::start_with(
            &["--modules", "accessibility,windows,hypr"],
            &[&config[..], &hyprland.env()].concat(),
        );
        let desktop = Desktop {
            folder,
            hyprland,
            core,
        };
        eventually(SHORT_WAIT, || desktop.windows()["glass"].is_object());
        desktop
    }

    fn windows(&self) -> Value {
        snap(&self.core.socket(), "windows")
    }

    fn glass(&self) -> Value {
        let windows = self.windows();
        json!([
            windows["glass"]["choice"],
            windows["glass"]["focused"],
            windows["panel_glass"]["choice"],
            windows["panel_glass"]["ground"],
            windows["transparency_reduced"],
        ])
    }

    fn is_reduced(&self) -> Value {
        snap(&self.core.socket(), "accessibility")["reduce_transparency"].take()
    }

    fn ask(&self, verb: &str, args: Value) {
        done_or_unheard(self.core.client(Role::Ctl).call(verb, args).unwrap());
    }

    fn settings(&self) -> String {
        fs::read_to_string(self.folder.join("mars/settings.toml")).unwrap()
    }

    fn terminal_background(&self) -> String {
        let file = self.folder.join("mars/theme/ghostty-glass");
        let text = fs::read_to_string(file).unwrap_or_default();
        text.lines().next().unwrap_or_default().to_string()
    }

    fn choices_runs(&self) -> usize {
        self.hyprland
            .asked()
            .iter()
            .filter(|request| *request == CHOICES_RUN_AGAIN)
            .count()
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.folder);
    }
}

#[test]
fn on_shows_solid_and_off_shows_the_choices_that_never_left_the_file() {
    let mut desktop = Desktop::with_settings("round", OWN_CHOICES);
    let own = json!(["custom", 70, "frosted", 85, false]);
    assert_eq!(desktop.glass(), own);
    let runs = desktop.choices_runs();
    desktop.ask("accessibility.set", json!({"reduce_transparency": true}));
    let solid = json!(["solid", 100, "solid", 100, true]);
    eventually(SHORT_WAIT, || desktop.glass() == solid);
    eventually(SHORT_WAIT, || desktop.choices_runs() == runs + 1);
    assert_eq!(desktop.terminal_background(), "background-opacity = 1.00");
    assert!(desktop.settings().starts_with(OWN_CHOICES));
    let runs = desktop.choices_runs();
    desktop.core.restart();
    eventually(SHORT_WAIT, || desktop.glass() == solid);
    eventually(SHORT_WAIT, || desktop.choices_runs() > runs);
    desktop.ask("accessibility.set", json!({"reduce_transparency": false}));
    eventually(SHORT_WAIT, || desktop.glass() == own);
    eventually(SHORT_WAIT, || {
        desktop.terminal_background() == "background-opacity = 0.70"
    });
    assert!(!desktop.settings().contains("reduce_transparency"));
    assert!(desktop.settings().starts_with(OWN_CHOICES));
}

#[test]
fn picking_solid_or_something_else_than_glass_leaves_it_on() {
    let desktop = Desktop::with_settings("stays", OWN_CHOICES);
    desktop.ask("accessibility.set", json!({"reduce_transparency": true}));
    for pick in [
        json!({"glass": "solid"}),
        json!({"panel_glass": "solid"}),
        json!({"throw": false}),
    ] {
        desktop.ask("windows.set", pick);
        assert_eq!(desktop.is_reduced(), json!(true));
    }
    let settings = desktop.settings();
    let windows = settings.split("[accessibility]").next().unwrap().trim_end();
    assert_eq!(windows, format!("{OWN_CHOICES}throw = false"));
}

#[test]
fn picking_another_glass_ends_it_and_the_rest_is_as_it_was_chosen() {
    let desktop = Desktop::with_settings("ends", OWN_CHOICES);
    desktop.ask("accessibility.set", json!({"reduce_transparency": true}));
    desktop.ask("windows.set", json!({"panel_glass": "clear"}));
    assert_eq!(desktop.is_reduced(), json!(false));
    let glass = desktop.glass();
    assert_eq!((&glass[0], &glass[1]), (&json!("custom"), &json!(70)));
    assert_eq!(glass[2], json!("clear"));
}

#[test]
fn a_number_of_ones_own_ends_it_too() {
    for (name, number) in [
        ("focused", json!({"glass_focused": 80})),
        ("rim", json!({"glass_rim": false})),
        ("ground", json!({"panel_ground": 40})),
    ] {
        let desktop = Desktop::with_settings(name, OWN_CHOICES);
        desktop.ask("accessibility.set", json!({"reduce_transparency": true}));
        desktop.ask("windows.set", number);
        assert_eq!(desktop.is_reduced(), json!(false), "{name}");
    }
}
