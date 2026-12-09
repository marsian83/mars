
use std::collections::HashMap;

use super::*;

const GOLDENS: &str = include_str!("../../../../../goldens/inbox_look.jsonl");

#[test]
fn text_times_and_for_you_against_their_python() {
    let (mut texts, mut times, mut chats) = (0, 0, 0);
    let mut zones: HashMap<String, TimeZone> = HashMap::new();
    for line in GOLDENS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        if let Some(t) = c.get("plain").and_then(Value::as_str) {
            assert_eq!(plain(t), c["out"].as_str().unwrap(), "{line}");
            texts += 1;
        } else if let Some(zone) = c.get("zone").and_then(Value::as_str) {
            let tz = zones
                .entry(zone.to_string())
                .or_insert_with(|| TimeZone::get(zone).unwrap());
            let (now, t) = (c["now"].as_i64().unwrap(), c["t"].as_i64().unwrap());
            assert_eq!(when(t, now, tz), c["when"].as_str().unwrap(), "{line}");
            if t != 0 {
                assert_eq!(
                    day_name(t, now, tz),
                    c["day_name"].as_str().unwrap(),
                    "{line}"
                );
                assert_eq!(
                    last_seen(t, now, tz),
                    c["last_seen"].as_str().unwrap(),
                    "{line}"
                );
            }
            times += 1;
        } else if let Some(chat) = c.get("chat") {
            assert_eq!(
                for_you(chat.as_object().unwrap()),
                c["for_you"].as_bool().unwrap(),
                "{line}"
            );
            chats += 1;
        }
    }
    assert_eq!((texts, times, chats), (2377, 5160, 598));
}
