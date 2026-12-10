use std::fs;
use std::path::Path;

use serde_json::Value;
use serde_json::json;

use super::steam_play;
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::Entry;
use crate::modules::theme::settings_file::GameModeSetting;
use crate::modules::theme::settings_file::HOLD_NOTIFICATIONS;
use crate::modules::theme::settings_file::KEEP_AWAKE;
use crate::modules::theme::settings_file::MUTE_CLICKS;
use crate::modules::theme::settings_file::OVERLAY;
use crate::modules::theme::settings_file::PERFORMANCE_ON_BATTERY;
use crate::modules::theme::settings_file::RENDER_SCALE;
use crate::modules::theme::settings_file::UPSCALE;
use crate::util;

const SWITCHES: [&str; 6] = [
    HOLD_NOTIFICATIONS,
    MUTE_CLICKS,
    KEEP_AWAKE,
    PERFORMANCE_ON_BATTERY,
    UPSCALE,
    OVERLAY,
];
const RENDER_SCALES: [f64; 3] = [0.5, 0.67, 0.77];
const SCALE_TOLERANCE: f64 = 0.001;
const OVERLAY_PROGRAM: &str = "mangohud";
const INSTALLED_PACKAGES: &str = "var/lib/pacman/local";
const STEAM_PACKAGE: &str = "steam";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Installed {
    pub(super) steam: bool,
    pub(super) upscaler: bool,
    pub(super) overlay: bool,
}

impl Installed {
    #[must_use]
    pub(super) fn on_this_machine() -> Installed {
        let sysroot = util::system_root();
        Installed {
            steam: has_package(&sysroot, STEAM_PACKAGE),
            upscaler: steam_play::ge_proton(&sysroot).is_some(),
            overlay: util::which(OVERLAY_PROGRAM).is_some(),
        }
    }
}

fn has_package(sysroot: &Path, wanted: &str) -> bool {
    let Ok(folders) = fs::read_dir(sysroot.join(INSTALLED_PACKAGES)) else {
        return false;
    };
    folders.flatten().any(|folder| {
        folder
            .file_name()
            .to_str()
            .and_then(package_name)
            .is_some_and(|name| name == wanted)
    })
}

fn package_name(folder: &str) -> Option<&str> {
    folder.rsplitn(3, '-').nth(2)
}

pub(super) fn entries(args: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let mut entries = Vec::new();
    for key in SWITCHES {
        match args.get(key) {
            None => {}
            Some(Value::Bool(on)) => entries.push((key, Entry::Flag(*on))),
            Some(_) => return Err(CmdError::bad_request(format!("{key}: true or false"))),
        }
    }
    if let Some(asked) = args.get(RENDER_SCALE) {
        let scale = asked
            .as_f64()
            .and_then(|asked| {
                RENDER_SCALES
                    .into_iter()
                    .find(|scale| (scale - asked).abs() < SCALE_TOLERANCE)
            })
            .ok_or_else(|| CmdError::bad_request(format!("{RENDER_SCALE}: 0.5, 0.67 or 0.77")))?;
        entries.push((RENDER_SCALE, Entry::Number(scale)));
    }
    if entries.is_empty() {
        return Err(CmdError::bad_request(format!(
            "{}: true or false, or {RENDER_SCALE}",
            SWITCHES.join(", ")
        )));
    }
    Ok(entries)
}

#[must_use]
pub(super) fn state(choices: &GameModeSetting, game: Option<&str>, installed: Installed) -> Value {
    let on = game.is_some();
    json!({
        "on": on,
        "game": game,
        "holds_notifications": on && choices.hold_notifications,
        "mutes_clicks": on && choices.mute_clicks,
        "performance": on && choices.performance_on_battery,
        "choices": {
            HOLD_NOTIFICATIONS: choices.hold_notifications,
            MUTE_CLICKS: choices.mute_clicks,
            KEEP_AWAKE: choices.keep_awake,
            PERFORMANCE_ON_BATTERY: choices.performance_on_battery,
            UPSCALE: choices.upscale,
            RENDER_SCALE: choices.render_scale,
            OVERLAY: choices.overlay,
        },
        "upscaler_installed": installed.upscaler,
        "overlay_installed": installed.overlay,
        "steam_installed": installed.steam,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flag_is_up_only_while_a_game_is_focused_and_its_switch_is_on() {
        let choices = GameModeSetting {
            mute_clicks: false,
            ..GameModeSetting::default()
        };
        let idle = state(&choices, None, Installed::default());
        assert_eq!(idle["on"], false);
        assert_eq!(idle["game"], Value::Null);
        assert_eq!(idle["holds_notifications"], false);
        assert_eq!(idle["choices"]["hold_notifications"], true);

        let playing = state(&choices, Some("Half-Life"), Installed::default());
        assert_eq!(playing["game"], "Half-Life");
        assert_eq!(playing["holds_notifications"], true);
        assert_eq!(playing["mutes_clicks"], false);
        assert_eq!(playing["performance"], false);
    }

    #[test]
    fn a_package_folder_is_its_name_then_version_and_release() {
        assert_eq!(package_name("steam-1.0.0.85-1"), Some("steam"));
        assert_eq!(
            package_name("steam-native-runtime-1.0.0.75-2"),
            Some("steam-native-runtime")
        );
        assert_eq!(package_name("lib32-mesa-1:25.1.0-1"), Some("lib32-mesa"));
        assert_eq!(package_name("steam-1.0"), None);
        assert_eq!(package_name("ALPM_DB_VERSION"), None);
    }

    #[test]
    fn a_change_names_switches_or_one_of_the_render_scales() {
        let asked = entries(&json!({"overlay": true, "render_scale": 0.5})).unwrap();
        assert_eq!(
            asked,
            [
                (OVERLAY, Entry::Flag(true)),
                (RENDER_SCALE, Entry::Number(0.5))
            ]
        );
        for wrong in [
            json!({}),
            json!({"overlay": "yes"}),
            json!({"render_scale": 0.9}),
            json!({"render_scale": "half"}),
        ] {
            assert_eq!(entries(&wrong).unwrap_err().code, "bad_request", "{wrong}");
        }
    }
}
