use std::io;
use std::path::PathBuf;

use super::glass::{self, Look};
use super::glass_presets::GlassPresets;
use crate::modules::theme::ghostty_file::ghostty_file_follows;
use crate::modules::theme::rendering::theme_dir;
use crate::modules::theme::settings_file::WindowsSetting;

const TERMINAL_CLASS: &str = "com.mitchellh.ghostty";
const GHOSTTY_GLASS_FILE: &str = "ghostty-glass";
const OPAQUE_PERCENT: i64 = 100;

#[must_use]
fn background_percent(
    saved: &WindowsSetting,
    shipped_solid_apps: &str,
    presets: &GlassPresets,
) -> i64 {
    let always_solid = glass::solid_apps_in_effect(saved, shipped_solid_apps)
        .iter()
        .any(|class| class == TERMINAL_CLASS);
    if always_solid {
        OPAQUE_PERCENT
    } else {
        Look::in_effect(saved, presets).focused
    }
}

fn ghostty_glass_text(
    saved: &WindowsSetting,
    shipped_solid_apps: &str,
    presets: &GlassPresets,
) -> String {
    let percent = background_percent(saved, shipped_solid_apps, presets);
    format!(
        "background-opacity = {}.{:02}\nbackground-opacity-cells = true\n",
        percent / OPAQUE_PERCENT,
        percent % OPAQUE_PERCENT
    )
}

fn ghostty_glass_file() -> PathBuf {
    theme_dir().join(GHOSTTY_GLASS_FILE)
}

pub(super) async fn ghostty_follows(
    saved: &WindowsSetting,
    shipped_solid_apps: &str,
    presets: &GlassPresets,
) -> io::Result<()> {
    let text = ghostty_glass_text(saved, shipped_solid_apps, presets);
    let file = ghostty_glass_file();
    tokio::task::spawn_blocking(move || ghostty_file_follows(&file, Some(&text)))
        .await
        .map_err(io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::windows::glass_presets::in_the_repo;

    const SHIPPED: &str = "mpv\nsteam\n";

    #[test]
    fn the_terminal_draws_its_background_at_the_focused_glass_unless_it_is_always_solid() {
        assert_eq!(
            background_percent(&WindowsSetting::default(), SHIPPED, &in_the_repo()),
            93
        );
        let clear = WindowsSetting {
            glass_focused: Some(68),
            ..WindowsSetting::default()
        };
        assert_eq!(background_percent(&clear, SHIPPED, &in_the_repo()), 68);
        assert_eq!(
            ghostty_glass_text(&clear, SHIPPED, &in_the_repo()),
            "background-opacity = 0.68\nbackground-opacity-cells = true\n"
        );
        let solid = WindowsSetting {
            glass_focused: Some(100),
            ..WindowsSetting::default()
        };
        assert_eq!(
            ghostty_glass_text(&solid, SHIPPED, &in_the_repo()),
            "background-opacity = 1.00\nbackground-opacity-cells = true\n"
        );
        let listed = WindowsSetting {
            glass_focused: Some(68),
            solid_apps: Some(format!("mpv {TERMINAL_CLASS}")),
            ..WindowsSetting::default()
        };
        assert_eq!(background_percent(&listed, SHIPPED, &in_the_repo()), 100);
        let out_of_range = WindowsSetting {
            glass_focused: Some(10),
            ..WindowsSetting::default()
        };
        assert_eq!(
            background_percent(&out_of_range, SHIPPED, &in_the_repo()),
            50
        );
        let shipped_with_terminal = format!("mpv\n{TERMINAL_CLASS}\n");
        assert_eq!(
            background_percent(
                &WindowsSetting::default(),
                &shipped_with_terminal,
                &in_the_repo()
            ),
            100
        );
    }
}
