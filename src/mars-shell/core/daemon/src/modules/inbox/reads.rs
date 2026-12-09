use std::collections::HashMap;

use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::bridge::{self, BridgeError};
use super::commands::{arg, arg_key};
use super::look::{self, int, text};
use super::markup;
use super::{Reader, now_s};
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::util::py;

const FIND_MOST: u32 = 60;
const PEOPLE_MOST: u32 = 8;
const STARRED_MOST: u32 = 200;
const NO_TIME: &str = "\u{2014}";
const LENGTHS: [(i64, &str); 4] = [
    (0, "Off"),
    (86_400, "24 hours"),
    (7 * 86_400, "7 days"),
    (90 * 86_400, "90 days"),
];
const SECONDS_PER_DAY: i64 = 86_400;
const SECONDS_PER_HOUR: i64 = 3600;
const KIND_GLYPHS: [(&str, &str); 12] = [
    ("image", "\u{F02E9}"),
    ("video", "\u{F0567}"),
    ("voice", "\u{F036C}"),
    ("audio", "\u{F0387}"),
    ("document", "\u{F0219}"),
    ("sticker", "\u{F0785}"),
    ("location", "\u{F034E}"),
    ("contact", "\u{F0004}"),
    ("poll", "\u{F0756}"),
    ("call", "\u{F03F2}"),
    ("deleted", "\u{F073A}"),
    ("once", "\u{F0209}"),
];

pub(super) fn receipt_when(t: i64, now: i64, tz: &TimeZone) -> String {
    let clock = look::fmt(t, tz, "%H:%M");
    match look::days_ago(t, now, tz) {
        d if d <= 0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        d if d < 7 => format!("{} {clock}", look::fmt(t, tz, "%a")),
        _ => format!("{} {clock}", look::fmt(t, tz, "%-d %b")),
    }
}

fn found_when(t: i64, now: i64, tz: &TimeZone) -> String {
    format!(
        "{} {}",
        look::day_name(t, now, tz),
        look::fmt(t, tz, "%H:%M")
    )
}

fn who_said(m: &Map<String, Value>) -> String {
    if py::truthy_opt(m.get("me")) {
        "You: ".into()
    } else if !text(m, "name").is_empty() {
        format!("{}: ", text(m, "name"))
    } else {
        String::new()
    }
}

fn found_rows(answer: &Value, query: &str, now: i64, tz: &TimeZone) -> Value {
    let rows: Vec<Value> = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| pair.get(1)?.as_object())
        .map(|m| {
            let ts = int(m.get("ts"));
            let words = format!(
                "{}{}",
                markup::escape(&who_said(m)),
                markup::excerpt(text(m, "text"), query)
            );
            json!({"id": text(m, "id"), "ts": ts, "when": found_when(ts, now, tz),
                   "words": markup::with_spaces_kept(&words)})
        })
        .collect();
    let said = match rows.len() {
        0 => "Nothing found".to_string(),
        n if n >= FIND_MOST as usize => format!("{n}+ found"),
        n => format!("{n} found"),
    };
    json!({"rows": rows, "said": said})
}

struct Receipt {
    name: String,
    delivered: i64,
    read: i64,
    played: i64,
}

fn receipts(answer: &Value) -> Vec<Receipt> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| Receipt {
            name: row[1].as_str().unwrap_or_default().to_string(),
            delivered: int(row.get(2)),
            read: int(row.get(3)),
            played: int(row.get(4)),
        })
        .collect()
}

fn receipt_row(name: &str, at: i64, now: i64, tz: &TimeZone) -> Value {
    let when = if at == 0 {
        NO_TIME.to_string()
    } else {
        receipt_when(at, now, tz)
    };
    json!({"name": name, "when": when})
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Heard {
    Voice,
    Other,
}

pub(super) fn info_sections(
    answer: &Value,
    group: bool,
    heard: Heard,
    now: i64,
    tz: &TimeZone,
) -> Value {
    let rows = receipts(answer);
    let voice = heard == Heard::Voice;
    let Some(first) = rows.first() else {
        return json!({"sections": []});
    };
    if !group {
        let mut lines = Vec::new();
        if voice {
            lines.push(receipt_row("Played", first.played, now, tz));
        }
        lines.push(receipt_row("Read", first.read, now, tz));
        lines.push(receipt_row("Delivered", first.delivered, now, tz));
        return json!({"sections": [{"title": "", "rows": lines}]});
    }
    let mut sections: Vec<(&str, Vec<(&str, i64)>)> = Vec::new();
    if voice {
        let played = rows
            .iter()
            .filter(|r| r.played != 0)
            .map(|r| (r.name.as_str(), r.played));
        sections.push(("Played by", played.collect()));
    }
    let read = rows
        .iter()
        .filter(|r| r.read != 0 && !(voice && r.played != 0))
        .map(|r| (r.name.as_str(), r.read));
    sections.push(("Read by", read.collect()));
    let delivered = rows
        .iter()
        .filter(|r| r.delivered != 0 && r.read == 0)
        .map(|r| (r.name.as_str(), r.delivered));
    sections.push(("Delivered to", delivered.collect()));
    let shown: Vec<Value> = sections
        .into_iter()
        .filter(|(_, people)| !people.is_empty())
        .map(|(title, mut people)| {
            people.sort_by_key(|&(_, at)| std::cmp::Reverse(at));
            let lines: Vec<Value> = people
                .iter()
                .map(|&(name, at)| receipt_row(name, at, now, tz))
                .collect();
            json!({"title": title, "rows": lines})
        })
        .collect();
    json!({"sections": shown})
}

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

pub(super) fn details(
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
        format!("Made{by} on {}", look::fmt(created, tz, "%-d %b %Y"))
    };
    let lengths: Vec<Value> = LENGTHS
        .iter()
        .map(|&(id, name)| json!({"id": id, "name": name, "current": id == expiration}))
        .collect();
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

fn kind_glyph(kind: &str) -> String {
    KIND_GLYPHS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(String::new(), |(_, glyph)| format!("{glyph} "))
}

fn starred_rows(
    service: &str,
    answer: &Value,
    names: &HashMap<String, String>,
    now: i64,
    tz: &TimeZone,
) -> Vec<Value> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| Some((pair.get(0)?.as_str()?, pair.get(1)?.as_object()?)))
        .map(|(chat, m)| {
            let ts = int(m.get("ts"));
            let chat_name = names
                .get(chat)
                .cloned()
                .unwrap_or_else(|| chat.split('@').next().unwrap_or("").to_string());
            let said = format!(
                "{}{}{}",
                who_said(m),
                kind_glyph(text(m, "kind")),
                py::split(text(m, "text")).join(" ")
            );
            json!({"service": service, "chat": chat, "chat_name": chat_name, "id": text(m, "id"),
                   "ts": ts, "when": found_when(ts, now, tz),
                   "words": markup::with_spaces_kept(&markup::escape(&said))})
        })
        .collect()
}

fn quoted_name(name: &str) -> String {
    if !name.contains([',', ';', ':', '<', '>', '@', '(', ')', '[', ']', '\\', '"']) {
        return name.to_string();
    }
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn people_rows(answer: &Value) -> Value {
    let people = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|person| {
            let name = person.get(0)?.as_str()?;
            let address = person.get(1)?.as_str()?;
            let line = if name.is_empty() || name == address {
                address.to_string()
            } else {
                format!("{} <{address}>", quoted_name(name))
            };
            Some(json!({"name": name, "address": address, "line": line}))
        })
        .take(PEOPLE_MOST as usize);
    Value::Array(people.collect())
}

pub(super) struct ReadCall {
    pub method: &'static str,
    pub args: Vec<Value>,
}

pub(super) fn failed(why: &BridgeError) -> CmdError {
    CmdError::new("failed", why.to_string())
}

impl Reader {
    pub(super) fn read_verb(&self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "inbox.search" => self.search(cmd),
            "inbox.message_info" => self.message_info(cmd),
            "inbox.starred" => self.starred(cmd),
            "inbox.chat_info" => self.chat_info(cmd),
            "inbox.draft" => self.draft(cmd),
            "inbox.people" => self.people(cmd),
            other => cmd
                .reply
                .err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    pub(super) fn answer_shaped<F>(&self, reply: Reply, service: &str, call: ReadCall, shape: F)
    where
        F: FnOnce(Value) -> Value + Send + 'static,
    {
        if let Err(refused) = bridge::gate(call.method, self.ctx.acting()) {
            return reply.err(refused);
        }
        let Some(bus) = self.bus_of(service) else {
            return reply.err(CmdError::not_found(format!("no inbox service {service}")));
        };
        let conn = self.conn.clone();
        self.ctx.spawn(async move {
            match bridge::call_json(&conn, &bus, call.method, &call.args).await {
                Ok(answer) => reply.ok(shape(answer)),
                Err(why) => reply.err(failed(&why)),
            }
        });
    }

    fn search(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        let query = py::strip(&arg(&cmd, "query")).to_string();
        if query.is_empty() {
            return cmd.reply.ok(json!({"rows": [], "said": ""}));
        }
        let tz = self.tz.clone();
        let args = vec![key.chat.into(), query.clone().into(), FIND_MOST.into()];
        let call = ReadCall {
            method: "Search",
            args,
        };
        self.answer_shaped(cmd.reply, &key.service, call, move |answer| {
            found_rows(&answer, &query, now_s(), &tz)
        });
    }

    fn message_info(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        let message = arg(&cmd, "message");
        let conversation = self.conversations.get(&key);
        let group = conversation.map_or(key.chat.ends_with("@g.us"), |c| {
            py::truthy_opt(c.model.chat.get("group"))
        });
        let heard = match conversation.and_then(|c| c.model.message_kind(&message)) {
            Some("voice") => Heard::Voice,
            _ => Heard::Other,
        };
        let tz = self.tz.clone();
        let args = vec![key.chat.into(), message.into()];
        let call = ReadCall {
            method: "MessageInfo",
            args,
        };
        self.answer_shaped(cmd.reply, &key.service, call, move |answer| {
            info_sections(&answer, group, heard, now_s(), &tz)
        });
    }

    fn chat_info(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        if look::app_of(&key.service).availability {
            return self.chat_info_watched(cmd);
        }
        let known = self
            .conversations
            .get(&key)
            .map(|c| c.model.chat.clone())
            .unwrap_or_default();
        let tz = self.tz.clone();
        let args = vec![key.chat.into()];
        let call = ReadCall {
            method: "ChatInfo",
            args,
        };
        self.answer_shaped(cmd.reply, &key.service, call, move |answer| {
            let info = answer.as_object().cloned().unwrap_or_default();
            details(&info, &known, &tz)
        });
    }

    fn draft(&self, cmd: Cmd) {
        let key = arg_key(&cmd);
        let call = ReadCall {
            method: "Draft",
            args: vec![key.chat.into()],
        };
        self.answer_shaped(cmd.reply, &key.service, call, |draft| draft);
    }

    fn people(&self, cmd: Cmd) {
        let service = arg(&cmd, "service");
        let call = ReadCall {
            method: "People",
            args: vec![arg(&cmd, "query").into(), PEOPLE_MOST.into()],
        };
        self.answer_shaped(cmd.reply, &service, call, |answer| people_rows(&answer));
    }

    fn chat_names(&self) -> HashMap<(String, String), String> {
        let mut names = HashMap::new();
        for recent in &self.recent {
            for chat in &recent.chats {
                names.insert(
                    (recent.service.clone(), text(chat, "id").to_string()),
                    text(chat, "name").to_string(),
                );
            }
        }
        for (key, conversation) in &self.conversations {
            let name = text(&conversation.model.chat, "name");
            if !name.is_empty() {
                names.insert((key.service.clone(), key.chat.clone()), name.to_string());
            }
        }
        names
    }

    fn starred(&self, cmd: Cmd) {
        let services: Vec<(String, String)> = self
            .services()
            .iter()
            .filter(|s| s.state() == super::chats::CONNECTED)
            .map(|s| (s.name.clone(), s.bus.clone()))
            .collect();
        let mut names_by_service: HashMap<String, HashMap<String, String>> = HashMap::new();
        for ((service, chat), name) in self.chat_names() {
            names_by_service
                .entry(service)
                .or_default()
                .insert(chat, name);
        }
        let (conn, tz) = (self.conn.clone(), self.tz.clone());
        self.ctx.spawn(async move {
            let mut rows = Vec::new();
            for (service, bus) in services {
                let Ok(answer) =
                    bridge::call_json(&conn, &bus, "Starred", &[STARRED_MOST.into()]).await
                else {
                    continue;
                };
                let names = names_by_service.remove(&service).unwrap_or_default();
                rows.extend(starred_rows(&service, &answer, &names, now_s(), &tz));
            }
            cmd.reply.ok(json!({"rows": rows}));
        });
    }
}

#[cfg(test)]
mod goldens;
