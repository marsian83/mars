use std::io;
use std::path::PathBuf;

use rustix::process::Signal;

use super::glass::{self, Look};
use crate::modules::theme::rendering::theme_dir;
use crate::modules::theme::settings_file::WindowsSetting;
use crate::util;

const TERMINAL_CLASS: &str = "com.mitchellh.ghostty";
const TERMINAL_COMMAND: &str = "ghostty";
const GHOSTTY_GLASS_FILE: &str = "ghostty-glass";
const OPAQUE_PERCENT: i64 = 100;

#[must_use]
fn background_percent(saved: &WindowsSetting) -> i64 {
    let always_solid = glass::solid_apps_in_effect(saved)
        .iter()
        .any(|class| class == TERMINAL_CLASS);
    if always_solid {
        OPAQUE_PERCENT
    } else {
        Look::in_effect(saved).focused
    }
}

fn ghostty_glass_text(saved: &WindowsSetting) -> String {
    let percent = background_percent(saved);
    format!(
        "background-opacity = {}.{:02}\nbackground-opacity-cells = true\n",
        percent / OPAQUE_PERCENT,
        percent % OPAQUE_PERCENT
    )
}

fn ghostty_glass_file() -> PathBuf {
    theme_dir().join(GHOSTTY_GLASS_FILE)
}

pub(super) async fn ghostty_follows(saved: &WindowsSetting) -> io::Result<()> {
    let text = ghostty_glass_text(saved);
    let file = ghostty_glass_file();
    if tokio::fs::read_to_string(&file)
        .await
        .is_ok_and(|written| written == text)
    {
        return Ok(());
    }
    if let Some(folder) = file.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    tokio::fs::write(&file, text).await?;
    tokio::task::spawn_blocking(|| util::signal_each_named(TERMINAL_COMMAND, Signal::USR2))
        .await
        .map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_draws_its_background_at_the_focused_glass_unless_it_is_always_solid() {
        assert_eq!(background_percent(&WindowsSetting::default()), 93);
        let clear = WindowsSetting {
            glass_focused: Some(68),
            ..WindowsSetting::default()
        };
        assert_eq!(background_percent(&clear), 68);
        assert_eq!(
            ghostty_glass_text(&clear),
            "background-opacity = 0.68\nbackground-opacity-cells = true\n"
        );
        let solid = WindowsSetting {
            glass_focused: Some(100),
            ..WindowsSetting::default()
        };
        assert_eq!(
            ghostty_glass_text(&solid),
            "background-opacity = 1.00\nbackground-opacity-cells = true\n"
        );
        let listed = WindowsSetting {
            glass_focused: Some(68),
            solid_apps: Some(format!("mpv {TERMINAL_CLASS}")),
            ..WindowsSetting::default()
        };
        assert_eq!(background_percent(&listed), 100);
        let out_of_range = WindowsSetting {
            glass_focused: Some(10),
            ..WindowsSetting::default()
        };
        assert_eq!(background_percent(&out_of_range), 50);
    }
}
