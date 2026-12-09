use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, SerializeDict, Type, Value};

/// Someone's availability: active or away, notifications paused, in a huddle, and their
/// custom status. One-to-one chats carry their person's, flat, under the same names.
#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
pub struct Availability {
    /// "active", "away", or "" when not known.
    pub presence: String,
    pub paused: bool,
    pub huddling: bool,
    /// The custom status's emoji (a character, or ":name:" for the workspace's own, its
    /// picture in `status_emoji_file`), its words, and when it clears (s; 0 never).
    pub status_emoji: String,
    pub status_emoji_file: String,
    pub status_text: String,
    pub status_until: i64,
}

/// Your own availability, as the `Me` property carries it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Me {
    /// Your name in the account, and your picture as a file ("" until it is fetched).
    pub name: String,
    pub picture: String,
    /// "active" or "away"; "" not known yet.
    pub presence: String,
    /// Away because you said so (not for being idle): it stays until you say otherwise.
    pub away_by_hand: bool,
    /// Notifications paused until then (s); 0 when they aren't.
    pub paused_until: i64,
    /// Your custom status: its emoji (a character, or ":name:" with its picture
    /// `emoji_file`), its words, and when it clears (s; 0 never).
    pub emoji: String,
    pub emoji_file: String,
    pub text: String,
    pub until: i64,
}

impl Me {
    /// As the bus carries it: a dict, empty for a service without one.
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
