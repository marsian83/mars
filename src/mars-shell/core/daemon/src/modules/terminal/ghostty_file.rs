use std::path::PathBuf;

use super::choices::Chosen;
use super::values::{RightClick, TextSize};
use crate::modules::theme::rendering::theme_dir;

pub(super) const FILE_NAME: &str = "ghostty-terminal";
const SECONDS_IN_A_MINUTE: u64 = 60;

pub(super) fn path() -> PathBuf {
    theme_dir().join(FILE_NAME)
}

pub(super) fn text(chosen: &Chosen) -> Option<String> {
    let lines = [
        chosen
            .text_size
            .and_then(TextSize::points)
            .map(|points| format!("font-size = {points}")),
        chosen
            .cursor
            .map(|cursor| format!("cursor-style = {}", cursor.name())),
        chosen
            .cursor_blink
            .map(|blink| format!("cursor-style-blink = {blink}")),
        chosen.copy_on_select.map(|copies| {
            let target = if copies { "both" } else { "primary" };
            format!("copy-on-select = {target}")
        }),
        chosen.right_click.map(|right_click| {
            let action = if right_click == RightClick::Paste {
                "paste"
            } else {
                "context-menu"
            };
            format!("right-click-action = {action}")
        }),
        chosen.notify.map(|notify| {
            let when = if notify { "unfocused" } else { "never" };
            format!("notify-on-command-finish = {when}")
        }),
        chosen
            .notify_after
            .map(|seconds| format!("notify-on-command-finish-after = {}", duration(seconds))),
        chosen
            .ask_before_closing
            .map(|ask| format!("confirm-close-surface = {ask}")),
    ];
    let mut text = String::new();
    for line in lines.into_iter().flatten() {
        text.push_str(&line);
        text.push('\n');
    }
    (!text.is_empty()).then_some(text)
}

fn duration(seconds: u64) -> String {
    if seconds < SECONDS_IN_A_MINUTE {
        format!("{seconds}s")
    } else {
        format!("{}m", seconds / SECONDS_IN_A_MINUTE)
    }
}

#[cfg(test)]
mod tests {
    use super::super::values::Cursor;
    use super::*;

    fn every_row() -> Chosen {
        Chosen {
            text_size: Some(TextSize::Large),
            cursor: Some(Cursor::Underline),
            cursor_blink: Some(true),
            copy_on_select: Some(true),
            right_click: Some(RightClick::Paste),
            notify: Some(false),
            notify_after: Some(300),
            ask_before_closing: Some(true),
        }
    }

    #[test]
    fn every_choice_has_its_line() {
        assert_eq!(
            text(&every_row()).as_deref(),
            Some(
                "font-size = 11.5\ncursor-style = underline\ncursor-style-blink = true\n\
                 copy-on-select = both\nright-click-action = paste\n\
                 notify-on-command-finish = never\nnotify-on-command-finish-after = 5m\n\
                 confirm-close-surface = true\n"
            )
        );
    }

    #[test]
    fn nothing_chosen_means_no_file() {
        assert_eq!(text(&Chosen::default()), None);
    }
}
