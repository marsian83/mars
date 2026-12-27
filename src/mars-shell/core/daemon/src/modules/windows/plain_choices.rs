use serde_json::Value;

use crate::mailbox::CmdError;
use crate::modules::theme::choice::Choice;
use crate::modules::theme::settings_file::{
    Entry, FLOATING_SNAP, FOCUS_FOLLOWS_POINTER, PRESS, SPACING, SWITCHER, THROW, THROW_CARRY,
};

pub(super) const SWITCHES: [&str; 4] = [PRESS, THROW, FOCUS_FOLLOWS_POINTER, FLOATING_SNAP];
pub(super) const SPACINGS: Choice = Choice {
    key: SPACING,
    names: &["none", "compact", "roomy"],
    default: "compact",
};
pub(super) const CARRIES: Choice = Choice {
    key: THROW_CARRY,
    names: &["short", "medium", "far"],
    default: "medium",
};
pub const SWITCHERS: Choice = Choice {
    key: SWITCHER,
    names: &["dock", "orbit", "pictures", "none"],
    default: "dock",
};

pub(super) fn entries(args: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let mut entries = Vec::new();
    for key in SWITCHES {
        match args.get(key) {
            None => {}
            Some(Value::Bool(on)) => entries.push((key, Entry::Flag(*on))),
            Some(_) => return Err(CmdError::bad_request(format!("{key}: true or false"))),
        }
    }
    let choices = [SPACINGS, CARRIES, SWITCHERS]
        .into_iter()
        .chain(super::layout::CHOICES);
    for choice in choices {
        if let Some(asked) = args.get(choice.key) {
            entries.push((choice.key, choice.entry(asked)?));
        }
    }
    Ok(entries)
}
