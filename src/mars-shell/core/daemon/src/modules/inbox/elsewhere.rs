use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::look::{self, int, text};
use super::markup;
use crate::util::date_words;
use crate::util::py;

const DAYS_SAID_BY_NAME: i64 = 7;

fn activity_line(activity: &str, m: &Map<String, Value>) -> String {
    match activity {
        "mention" => "mentioned you".into(),
        "reaction" => match py::split(text(m, "reactions")).first() {
            Some(emoji) => format!("reacted {} to yours", markup::emoji_style(emoji)),
            None => "reacted to yours".into(),
        },
        "reply" => "replied".into(),
        "invite" => "invited you".into(),
        _ => String::new(),
    }
}

pub(super) fn goes_line(at: i64, now: i64, tz: &TimeZone) -> String {
    let time = look::fmt(at, tz, date_words::time());
    let day = match -look::days_ago(at, now, tz) {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        ahead if (2..DAYS_SAID_BY_NAME).contains(&ahead) => look::fmt(at, tz, "%A"),
        _ => look::fmt(at, tz, date_words::day()),
    };
    format!("Sends {day} at {time}")
}

pub(super) fn dress(row: &mut Map<String, Value>, m: &Map<String, Value>, now: i64, tz: &TimeZone) {
    let origin = text(m, "origin");
    if origin.is_empty() {
        return;
    }
    let scheduled = int(m.get("scheduled"));
    if scheduled > 0 {
        row.insert("goes".into(), goes_line(scheduled, now, tz).into());
    }
    let (id, parent) = (text(m, "id"), text(m, "parent"));
    let replies_of = if !parent.is_empty() {
        parent
    } else if int(m.get("replies")) > 0 {
        id
    } else {
        ""
    };
    row.insert(
        "opens".into(),
        json!({"chat": origin, "parent": replies_of, "message": id}),
    );
    let activity = text(m, "activity");
    if !activity.is_empty() {
        row.insert("activity_line".into(), activity_line(activity, m).into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scheduled_message_says_when_it_goes() {
        let tz = TimeZone::get("Europe/Berlin").unwrap();
        let now = 1_794_745_800;
        let at = |days: i64, hour: i64| look::day_start(now, &tz) + days * 86_400 + hour * 3600;
        assert_eq!(goes_line(at(0, 18), now, &tz), "Sends today at 18:00");
        assert_eq!(goes_line(at(1, 9), now, &tz), "Sends tomorrow at 09:00");
        let in_three_days = goes_line(at(3, 9), now, &tz);
        assert!(in_three_days.ends_with("day at 09:00"), "{in_three_days}");
        assert_eq!(
            goes_line(at(30, 9), now, &tz),
            format!("Sends {} at 09:00", look::fmt(at(30, 9), &tz, "%-d %b"))
        );
        assert_eq!(
            goes_line(at(-2, 9), now, &tz),
            format!("Sends {} at 09:00", look::fmt(at(-2, 9), &tz, "%-d %b"))
        );
    }
}
