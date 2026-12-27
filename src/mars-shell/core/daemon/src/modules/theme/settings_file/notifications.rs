use toml_edit::{Item, Table};

use super::keys::{
    LOCK_SCREEN_NOTIFICATIONS, NIGHT, NIGHT_DAYS, NIGHT_FROM, NIGHT_TO, WHILE_SHARING,
};
use super::table_values::{flag_in, text_in, texts_in};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationsSetting {
    pub while_sharing: bool,
    pub night: bool,
    pub night_days: Option<Vec<String>>,
    pub night_from: Option<String>,
    pub night_to: Option<String>,
}

impl Default for NotificationsSetting {
    fn default() -> NotificationsSetting {
        NotificationsSetting {
            while_sharing: true,
            night: false,
            night_days: None,
            night_from: None,
            night_to: None,
        }
    }
}

pub(super) fn notifications_in(table: Option<&Table>) -> NotificationsSetting {
    let defaults = NotificationsSetting::default();
    NotificationsSetting {
        while_sharing: flag_in(table, WHILE_SHARING).unwrap_or(defaults.while_sharing),
        night: flag_in(table, NIGHT).unwrap_or(defaults.night),
        night_days: table
            .is_some_and(|table| table.contains_key(NIGHT_DAYS))
            .then(|| texts_in(table, NIGHT_DAYS)),
        night_from: text_in(table, NIGHT_FROM),
        night_to: text_in(table, NIGHT_TO),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LockedNotes {
    #[default]
    Nothing,
    HowMany,
    WhichApps,
}

impl LockedNotes {
    const ALL: [LockedNotes; 3] = [
        LockedNotes::Nothing,
        LockedNotes::HowMany,
        LockedNotes::WhichApps,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            LockedNotes::Nothing => "none",
            LockedNotes::HowMany => "count",
            LockedNotes::WhichApps => "apps",
        }
    }

    #[must_use]
    pub fn named(name: &str) -> Option<LockedNotes> {
        LockedNotes::ALL
            .into_iter()
            .find(|choice| choice.name() == name)
    }
}

pub(super) fn locked_notes_in(table: Option<&Table>) -> LockedNotes {
    let saved = table.and_then(|table| table.get(LOCK_SCREEN_NOTIFICATIONS));
    match saved.and_then(Item::as_bool) {
        Some(true) => LockedNotes::HowMany,
        Some(false) => LockedNotes::Nothing,
        None => saved
            .and_then(Item::as_str)
            .and_then(LockedNotes::named)
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use toml_edit::DocumentMut;

    use super::*;

    fn read(text: &str) -> DocumentMut {
        text.parse().expect("toml")
    }

    #[test]
    fn the_lock_screens_old_switch_reads_as_the_new_choice() {
        for (text, choice) in [
            ("notifications = true", LockedNotes::HowMany),
            ("notifications = false", LockedNotes::Nothing),
            ("notifications = \"apps\"", LockedNotes::WhichApps),
            ("notifications = \"everything\"", LockedNotes::Nothing),
            ("", LockedNotes::Nothing),
        ] {
            assert_eq!(
                locked_notes_in(Some(read(text).as_table())),
                choice,
                "{text}"
            );
        }
    }

    #[test]
    fn sharing_is_quiet_and_nights_are_not_until_chosen() {
        let unsaved = notifications_in(None);
        assert!(unsaved.while_sharing && !unsaved.night);
        assert_eq!(unsaved.night_days, None);
        let saved = read("while_sharing = false\nnight = true\nnight_days = [\"fri\"]");
        let saved = notifications_in(Some(saved.as_table()));
        assert!(!saved.while_sharing && saved.night);
        assert_eq!(saved.night_days, Some(vec!["fri".to_string()]));
    }
}
