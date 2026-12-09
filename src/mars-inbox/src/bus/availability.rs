use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, SerializeDict, Type, Value};

#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
pub(crate) struct Availability {
    pub presence: String,
    pub paused: bool,
    pub huddling: bool,
    pub status_emoji: String,
    pub status_emoji_file: String,
    pub status_text: String,
    pub status_until: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Me {
    pub name: String,
    pub picture: String,
    pub presence: String,
    pub away_by_hand: bool,
    pub paused_until: i64,
    pub emoji: String,
    pub emoji_file: String,
    pub text: String,
    pub until: i64,
}

impl Me {
    pub(super) fn dict(found: Option<Self>) -> HashMap<String, OwnedValue> {
        let Some(me) = found else {
            return HashMap::new();
        };
        let fields: [(&str, Value); 9] = [
            ("name", me.name.into()),
            ("picture", me.picture.into()),
            ("presence", me.presence.into()),
            ("away_by_hand", me.away_by_hand.into()),
            ("paused_until", me.paused_until.into()),
            ("emoji", me.emoji.into()),
            ("emoji_file", me.emoji_file.into()),
            ("text", me.text.into()),
            ("until", me.until.into()),
        ];
        fields
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_string(), value.try_into_owned().ok()?)))
            .collect()
    }
}
