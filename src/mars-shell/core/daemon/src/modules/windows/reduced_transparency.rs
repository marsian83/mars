use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    Entry, GLASS, GLASS_BEND, GLASS_BLUR, GLASS_DARKEN, GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM,
    PANEL_BEND, PANEL_DARKEN, PANEL_EDGE, PANEL_GLASS, PANEL_GROUND, PANEL_RIM, SOLID,
};

const GLASS_KEYS: [&str; 13] = [
    GLASS,
    GLASS_FOCUSED,
    GLASS_OTHERS,
    GLASS_BLUR,
    GLASS_DARKEN,
    GLASS_BEND,
    GLASS_RIM,
    PANEL_GLASS,
    PANEL_GROUND,
    PANEL_EDGE,
    PANEL_DARKEN,
    PANEL_BEND,
    PANEL_RIM,
];

pub(super) fn log_if_missed(followed: &Result<(), CmdError>) {
    if let Err(error) = followed {
        log::warn!(
            "windows: Reduce transparency reaches Hyprland at its next load: {}",
            error.msg
        );
    }
}

pub(super) fn is_glass(key: &str) -> bool {
    GLASS_KEYS.contains(&key)
}

pub(super) fn lets_through(entries: &[(&'static str, Entry)]) -> bool {
    entries.iter().any(|(key, entry)| {
        [GLASS, PANEL_GLASS].contains(key)
            && matches!(entry, Entry::Text(choice) if choice != SOLID)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(key: &'static str, choice: &str) -> (&'static str, Entry) {
        (key, Entry::Text(choice.into()))
    }

    #[test]
    fn only_another_glass_than_solid_lets_the_desktop_through() {
        assert!(lets_through(&[text(GLASS, "frosted")]));
        assert!(lets_through(&[text(PANEL_GLASS, "follow")]));
        assert!(lets_through(&[
            text(GLASS, "solid"),
            text(PANEL_GLASS, "clear")
        ]));
        assert!(!lets_through(&[
            text(GLASS, "solid"),
            (GLASS_FOCUSED, Entry::Integer(100))
        ]));
        assert!(!lets_through(&[text("spacing", "roomy")]));
    }
}
