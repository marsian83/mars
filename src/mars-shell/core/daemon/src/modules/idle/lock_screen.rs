use serde_json::{Value, json};

use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    Entry, LOCK_SCREEN_MESSAGE, LOCK_SCREEN_MUSIC, LOCK_SCREEN_NOTIFICATIONS, LockScreenSetting,
    LockedNotes,
};

const MESSAGE_LONGEST: usize = 60;

#[must_use]
pub(super) fn published(setting: &LockScreenSetting) -> Value {
    json!({
        LOCK_SCREEN_MESSAGE: setting.message.as_deref().map(one_line).unwrap_or_default(),
        LOCK_SCREEN_MUSIC: setting.music.unwrap_or(true),
        LOCK_SCREEN_NOTIFICATIONS: setting.notifications.name(),
    })
}

pub(super) fn entries(asked: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let mut entries = Vec::new();
    if let Some(message) = asked.get(LOCK_SCREEN_MESSAGE) {
        entries.push((LOCK_SCREEN_MESSAGE, message_entry(message)?));
    }
    if let Some(shown) = asked.get(LOCK_SCREEN_MUSIC) {
        let shown = shown
            .as_bool()
            .ok_or_else(|| CmdError::bad_request(format!("{LOCK_SCREEN_MUSIC}: true or false")))?;
        entries.push((LOCK_SCREEN_MUSIC, Entry::Flag(shown)));
    }
    if let Some(shown) = asked.get(LOCK_SCREEN_NOTIFICATIONS) {
        let shown = shown.as_str().and_then(LockedNotes::named).ok_or_else(|| {
            CmdError::bad_request(format!("{LOCK_SCREEN_NOTIFICATIONS}: none, count or apps"))
        })?;
        entries.push((LOCK_SCREEN_NOTIFICATIONS, Entry::Text(shown.name().into())));
    }
    if entries.is_empty() {
        return Err(CmdError::bad_request(
            "lock_screen: {message?, music?, notifications?}".into(),
        ));
    }
    Ok(entries)
}

fn message_entry(asked: &Value) -> Result<Entry, CmdError> {
    let message = asked
        .as_str()
        .map(one_line)
        .filter(|message| message.chars().count() <= MESSAGE_LONGEST)
        .ok_or_else(|| {
            CmdError::bad_request(format!(
                "{LOCK_SCREEN_MESSAGE}: text of at most {MESSAGE_LONGEST} characters"
            ))
        })?;
    Ok(if message.is_empty() {
        Entry::Absent
    } else {
        Entry::Text(message)
    })
}

fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(asked: &str) -> Result<Entry, CmdError> {
        message_entry(&json!(asked))
    }

    #[test]
    fn unsaved_it_shows_the_music_and_nothing_else() {
        assert_eq!(
            published(&LockScreenSetting::default()),
            json!({"message": "", "music": true, "notifications": "none"})
        );
    }

    #[test]
    fn a_message_is_one_short_line() {
        assert!(matches!(
            message("  If found,\n call\u{7} Alice  "),
            Ok(Entry::Text(text)) if text == "If found, call Alice"
        ));
        assert!(matches!(message(" \n "), Ok(Entry::Absent)));
        assert!(message(&"é".repeat(MESSAGE_LONGEST)).is_ok());
        assert!(message(&"é".repeat(MESSAGE_LONGEST + 1)).is_err());
    }

    #[test]
    fn a_change_names_something_and_a_switch_is_on_or_off() {
        for wrong in [
            json!({}),
            json!({"music": "yes"}),
            json!({"message": 3}),
            json!({"notifications": true}),
            json!({"notifications": "some"}),
        ] {
            assert_eq!(entries(&wrong).unwrap_err().code, "bad_request", "{wrong}");
        }
        assert_eq!(entries(&json!({"music": false})).unwrap().len(), 1);
        assert!(matches!(
            entries(&json!({"notifications": "apps"})).unwrap()[..],
            [(LOCK_SCREEN_NOTIFICATIONS, Entry::Text(ref choice))] if choice == "apps"
        ));
    }
}
