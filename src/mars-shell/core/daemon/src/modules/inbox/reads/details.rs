use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::super::look::{self, int, text};
use crate::util::date_words;
use crate::util::py;

const LENGTHS: [(i64, &str); 4] = [
    (0, "Off"),
    (86_400, "24 hours"),
    (7 * 86_400, "7 days"),
    (90 * 86_400, "90 days"),
];
const SECONDS_PER_DAY: i64 = 86_400;
const SECONDS_PER_HOUR: i64 = 3600;

pub(super) fn length_name(seconds: i64) -> String {
    if let Some((_, name)) = LENGTHS.iter().find(|(s, _)| *s == seconds) {
        return (*name).to_string();
    }
    if seconds % SECONDS_PER_DAY == 0 {
        format!("{} days", seconds / SECONDS_PER_DAY)
    } else {
        format!("{} hours", py::floordiv(seconds, SECONDS_PER_HOUR))
    }
}

fn info_sub(info: &Map<String, Value>, group: bool, members: usize) -> String {
    let mut said = Vec::new();
    if group && members > 0 {
        let plural = if members == 1 { "" } else { "s" };
        said.push(format!("Group · {members} member{plural}"));
    } else if group {
        said.push("Group".into());
    } else if !text(info, "number").is_empty() && text(info, "number") != text(info, "name") {
        said.push(text(info, "number").to_string());
    }
    if py::truthy_opt(info.get("business")) {
        said.push("Business".into());
    }
    said.join(" · ")
}

fn member_row(member: &Value) -> Value {
    let field = |i: usize| member.get(i).and_then(Value::as_str).unwrap_or_default();
    let role_said = field(2);
    let role = role_said.split_whitespace().last().unwrap_or("");
    let role_name = match role {
        "owner" => "Owner",
        "admin" => "Admin",
        _ => "",
    };
    json!({"id": field(0), "name": field(1), "picture": field(3), "role": role,
           "role_name": role_name, "you": role_said.starts_with("you")})
}

pub(crate) fn details(
    info: &Map<String, Value>,
    known: &Map<String, Value>,
    tz: &TimeZone,
) -> Value {
    let group = py::truthy_opt(info.get("group"));
    let members: Vec<Value> = info
        .get("members")
        .and_then(Value::as_array)
        .map(|m| m.iter().map(member_row).collect())
        .unwrap_or_default();
    let expiration = int(info.get("expiration"));
    let created = int(info.get("created"));
    let made = if created == 0 {
        String::new()
    } else {
        let by = Some(text(info, "creator"))
            .filter(|c| !c.is_empty())
            .map_or(String::new(), |c| format!(" by {c}"));
        format!(
            "Made{by} on {}",
            look::fmt(created, tz, date_words::day_and_year())
        )
    };
    let lengths: Vec<Value> = if info.contains_key("expiration") {
        LENGTHS
            .iter()
            .map(|&(id, name)| json!({"id": id, "name": name, "current": id == expiration}))
            .collect()
    } else {
        Vec::new()
    };
    let picture = Some(text(info, "picture"))
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| text(known, "picture"));
    json!({
        "name": text(info, "name"), "picture": picture, "group": group,
        "sub": info_sub(info, group, members.len()), "about": py::strip(text(info, "about")),
        "made": made, "expiration": expiration, "expiration_name": length_name(expiration),
        "lengths": lengths, "can_invite": group && (py::truthy_opt(info.get("admin")) || !py::truthy_opt(info.get("locked"))),
        "admin": py::truthy_opt(info.get("admin")), "blocked": py::truthy_opt(info.get("blocked")), "members": members,
    })
}
