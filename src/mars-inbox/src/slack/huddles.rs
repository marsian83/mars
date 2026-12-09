use crate::lock::lock;
use std::collections::HashMap;

use serde_json::Value;

use super::Sl;
use crate::clock::whole_secs;
use std::time::Duration;

const STALE_AFTER: Duration = Duration::from_hours(12);

pub(super) type Rooms = HashMap<String, String>;

pub(super) fn link(team: &str, chat: &str) -> String {
    format!("https://app.slack.com/huddle/{team}/{chat}")
}

pub(super) fn is_on(room: &Value) -> bool {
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

pub(super) fn take_room(rooms: &mut Rooms, room: &Value, told: &str) -> Vec<String> {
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

pub(super) fn from_message(sl: &Sl, chat: &str, message: &Value, now: i64) -> Vec<String> {
    if message.get("subtype").and_then(Value::as_str) != Some("huddle_thread") {
        return Vec::new();
    }
    let Some(room) = message.get("room") else {
        return Vec::new();
    };
    let started = room.get("date_start").and_then(Value::as_i64).unwrap_or(0);
    if is_on(room) && now - started > whole_secs(STALE_AFTER) {
        return Vec::new();
    }
    take_room(&mut lock(&sl.huddles), room, chat)
}

pub(super) fn from_event(sl: &Sl, event: &Value) -> Vec<String> {
    let Some(room) = event.get("room") else {
        return Vec::new();
    };
    let told = event
        .pointer("/huddle/channel_id")
        .and_then(Value::as_str)
        .or_else(|| event.get("channel_id").and_then(Value::as_str))
        .unwrap_or_default();
    take_room(&mut lock(&sl.huddles), room, told)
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
