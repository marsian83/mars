use serde_json::Value;

use super::values::{Cursor, RightClick, TextSize, Values};
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    Entry, TERMINAL_ASK_BEFORE_CLOSING, TERMINAL_COLOUR, TERMINAL_COPY_ON_SELECT, TERMINAL_CURSOR,
    TERMINAL_CURSOR_BLINK, TERMINAL_NOTIFY, TERMINAL_NOTIFY_AFTER, TERMINAL_RIGHT_CLICK,
    TERMINAL_SUGGEST, TERMINAL_TEXT_SIZE, TerminalSetting,
};

const NOTIFY_AFTER_SECONDS: [u64; 3] = [10, 60, 300];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Chosen {
    pub(super) text_size: Option<TextSize>,
    pub(super) cursor: Option<Cursor>,
    pub(super) cursor_blink: Option<bool>,
    pub(super) copy_on_select: Option<bool>,
    pub(super) right_click: Option<RightClick>,
    pub(super) notify: Option<bool>,
    pub(super) notify_after: Option<u64>,
    pub(super) ask_before_closing: Option<bool>,
}

impl Chosen {
    pub(super) fn of(setting: &TerminalSetting) -> Chosen {
        Chosen {
            text_size: setting.text_size.as_deref().and_then(TextSize::named),
            cursor: setting.cursor.as_deref().and_then(Cursor::named),
            cursor_blink: setting.cursor_blink,
            copy_on_select: setting.copy_on_select,
            right_click: setting.right_click.as_deref().and_then(RightClick::named),
            notify: setting.notify,
            notify_after: setting
                .notify_after
                .and_then(|seconds| u64::try_from(seconds).ok())
                .filter(|seconds| NOTIFY_AFTER_SECONDS.contains(seconds)),
            ask_before_closing: setting.ask_before_closing,
        }
    }
}

pub(super) const WHILE_TYPING: [&str; 2] = [TERMINAL_SUGGEST, TERMINAL_COLOUR];

pub(super) fn without_own(
    entries: Vec<(&'static str, Entry)>,
    own: &Values,
) -> Vec<(&'static str, Entry)> {
    entries
        .into_iter()
        .map(|(key, entry)| {
            let is_own = own.entry(key).is_some_and(|own| own == entry);
            (key, if is_own { Entry::Absent } else { entry })
        })
        .collect()
}

pub(super) fn entries(args: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let rows = args
        .as_object()
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| CmdError::bad_request("a row of the Terminal page and its value".into()))?;
    rows.iter().map(|(key, value)| entry(key, value)).collect()
}

fn entry(key: &str, value: &Value) -> Result<(&'static str, Entry), CmdError> {
    let taken = match key {
        TERMINAL_TEXT_SIZE => named(value, |name| TextSize::named(name).is_some())
            .map(|entry| (TERMINAL_TEXT_SIZE, entry)),
        TERMINAL_CURSOR => {
            named(value, |name| Cursor::named(name).is_some()).map(|entry| (TERMINAL_CURSOR, entry))
        }
        TERMINAL_RIGHT_CLICK => named(value, |name| RightClick::named(name).is_some())
            .map(|entry| (TERMINAL_RIGHT_CLICK, entry)),
        TERMINAL_CURSOR_BLINK => flag(value).map(|entry| (TERMINAL_CURSOR_BLINK, entry)),
        TERMINAL_SUGGEST => flag(value).map(|entry| (TERMINAL_SUGGEST, entry)),
        TERMINAL_COLOUR => flag(value).map(|entry| (TERMINAL_COLOUR, entry)),
        TERMINAL_COPY_ON_SELECT => flag(value).map(|entry| (TERMINAL_COPY_ON_SELECT, entry)),
        TERMINAL_NOTIFY => flag(value).map(|entry| (TERMINAL_NOTIFY, entry)),
        TERMINAL_ASK_BEFORE_CLOSING => {
            flag(value).map(|entry| (TERMINAL_ASK_BEFORE_CLOSING, entry))
        }
        TERMINAL_NOTIFY_AFTER => notify_after(value).map(|entry| (TERMINAL_NOTIFY_AFTER, entry)),
        _ => None,
    };
    taken.ok_or_else(|| CmdError::bad_request(format!("{key}: not a row and value of Terminal")))
}

fn named(value: &Value, is_known: impl Fn(&str) -> bool) -> Option<Entry> {
    value
        .as_str()
        .filter(|name| is_known(name))
        .map(|name| Entry::Text(name.to_string()))
}

fn flag(value: &Value) -> Option<Entry> {
    value.as_bool().map(Entry::Flag)
}

fn notify_after(value: &Value) -> Option<Entry> {
    let seconds = value
        .as_u64()
        .filter(|seconds| NOTIFY_AFTER_SECONDS.contains(seconds))?;
    i64::try_from(seconds).ok().map(Entry::Integer)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_wrong_key_or_value_refuses_the_whole_command() {
        for args in [
            json!({}),
            json!([]),
            json!({"prompt": "arrow"}),
            json!({"cursor": "hollow"}),
            json!({"notify_after": 30}),
            json!({"notify": "yes"}),
            json!({"notify": true, "text_size": "huge"}),
        ] {
            let refused = entries(&args).err().map(|error| error.code);
            assert_eq!(refused, Some("bad_request"), "{args}");
        }
    }

    #[test]
    fn a_value_nobody_can_pick_in_the_file_counts_as_not_chosen() {
        let setting = TerminalSetting {
            text_size: Some("huge".into()),
            cursor: Some("hollow".into()),
            notify_after: Some(-1),
            ..TerminalSetting::default()
        };
        assert_eq!(Chosen::of(&setting), Chosen::default());
    }

    #[test]
    fn a_pick_that_is_the_persons_own_value_takes_the_key_away() {
        let own = Values {
            cursor: Cursor::Bar,
            ..Values::MARS
        };
        let picked =
            entries(&json!({"cursor": "bar", "notify_after": 60, "suggest": true})).unwrap();
        let mut kept = without_own(picked, &own);
        kept.sort_by_key(|(key, _)| *key);
        assert_eq!(
            kept,
            [
                (TERMINAL_CURSOR, Entry::Absent),
                (TERMINAL_NOTIFY_AFTER, Entry::Integer(60)),
                (TERMINAL_SUGGEST, Entry::Flag(true)),
            ]
        );
    }
}
