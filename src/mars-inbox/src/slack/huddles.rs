//! Huddles: which chats have one going on, from the socket's `sh_room_join`, `sh_room_leave`
//! and `sh_room_update` and from `huddle_thread` messages (whose `room` says who is there and
//! whether it ended). Joining is the web client's: the shell opens the huddle's address.

use std::collections::HashMap;

use serde_json::Value;

use super::Sl;

/// A `huddle_thread` message older than this isn't taken to mean a huddle is on (its end
/// may have been missed).
const STALE_AFTER: i64 = 12 * 3600;

/// The chats with a huddle on, each with its room's id.
pub type Rooms = HashMap<String, String>;

/// Where a huddle opens in the browser (the web client joins it there).
pub fn link(team: &str, chat: &str) -> String {
    format!("https://app.slack.com/huddle/{team}/{chat}")
}

/// Whether a room is going on now: someone is in it and it hasn't ended.
pub fn is_on(room: &Value) -> bool {
    let ended = room
        .get("has_ended")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || room.get("date_end").and_then(Value::as_i64).unwrap_or(0) > 0;
    let present = room
        .get("participants")
        .and_then(Value::as_array)
        .is_some_and(|people| !people.is_empty());
    !ended && present
}

/// The chats a room is in: its own list, else the one it was told about.
fn chats_of(room: &Value, told: &str) -> Vec<String> {
    let mut chats: Vec<String> = room
        .get("channels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if chats.is_empty() && !told.is_empty() {
        chats.push(told.to_string());
    }
    chats
}

/// A room as it is now, into `rooms`; the chats whose huddle came or went.
pub fn take_room(rooms: &mut Rooms, room: &Value, told: &str) -> Vec<String> {
    let id = room.get("id").and_then(Value::as_str).unwrap_or_default();
    let on = is_on(room);
    let mut moved = Vec::new();
    for chat in chats_of(room, told) {
        let was = rooms.contains_key(&chat);
        if on {
            rooms.insert(chat.clone(), id.to_string());
        } else if rooms
            .get(&chat)
            .is_some_and(|held| held == id || id.is_empty())
        {
            rooms.remove(&chat);
        }
        if was != rooms.contains_key(&chat) {
            moved.push(chat);
        }
    }
    moved
}

/// A message in `chat` that may be a huddle's (`huddle_thread`): the chats whose huddle
/// came or went. One from long ago is only believed when it says the huddle ended.
pub fn from_message(sl: &Sl, chat: &str, message: &Value, now: i64) -> Vec<String> {
    if message.get("subtype").and_then(Value::as_str) != Some("huddle_thread") {
        return Vec::new();
    }
    let Some(room) = message.get("room") else {
        return Vec::new();
    };
    let started = room.get("date_start").and_then(Value::as_i64).unwrap_or(0);
    if is_on(room) && now - started > STALE_AFTER {
        return Vec::new();
    }
    take_room(&mut sl.huddles.lock().unwrap(), room, chat)
}

/// The socket's `sh_room_*`: the chats whose huddle came or went.
pub fn from_event(sl: &Sl, event: &Value) -> Vec<String> {
    let Some(room) = event.get("room") else {
        return Vec::new();
    };
    let told = event
        .pointer("/huddle/channel_id")
        .and_then(Value::as_str)
        .or_else(|| event.get("channel_id").and_then(Value::as_str))
        .unwrap_or_default();
    take_room(&mut sl.huddles.lock().unwrap(), room, told)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_huddle_is_on_while_someone_is_in_it() {
        let mut rooms = Rooms::new();
        let prewarmed =
            json!({"id": "R1", "channels": ["C1"], "participants": [], "is_prewarmed": true});
        assert!(take_room(&mut rooms, &prewarmed, "").is_empty());
        let joined = json!({"id": "R1", "channels": ["C1"], "participants": ["U1"], "has_ended": false, "date_end": 0});
        assert_eq!(take_room(&mut rooms, &joined, ""), ["C1"]);
        assert!(
            take_room(&mut rooms, &joined, "").is_empty(),
            "no change, nothing moved"
        );
        let other = json!({"id": "R2", "participants": [], "has_ended": true});
        assert!(
            take_room(&mut rooms, &other, "C1").is_empty(),
            "another room's end leaves this one"
        );
        let ended = json!({"id": "R1", "channels": ["C1"], "participants": [], "has_ended": true, "date_end": 50});
        assert_eq!(take_room(&mut rooms, &ended, ""), ["C1"]);
        assert!(rooms.is_empty());
        assert_eq!(link("T1", "C1"), "https://app.slack.com/huddle/T1/C1");
    }

    #[test]
    fn huddle_messages_from_history_and_the_socket() {
        let sl = Sl::for_tests(crate::store::Store::in_memory().unwrap());
        let message = |start: i64| {
            json!({"type": "message", "subtype": "huddle_thread", "ts": "1.0",
            "room": {"id": "R1", "participants": ["U1"], "date_start": start, "has_ended": false}})
        };
        assert!(
            from_message(&sl, "C1", &message(0), 100_000).is_empty(),
            "too old to believe"
        );
        assert_eq!(from_message(&sl, "C1", &message(99_000), 100_000), ["C1"]);
        let left = json!({"type": "sh_room_leave", "user": "U1", "huddle": {"channel_id": "C1"},
            "room": {"id": "R1", "participants": [], "has_ended": true}});
        assert_eq!(from_event(&sl, &left), ["C1"]);
        assert!(sl.huddles.lock().unwrap().is_empty());
    }
}
