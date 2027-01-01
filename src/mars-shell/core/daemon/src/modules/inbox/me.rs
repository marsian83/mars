use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use serde_json::{Map, Value, json};

use super::acting::flag;
use super::availability::{self, Availability};
use super::bridge::{self, BridgeError};
use super::chat_lists::{Spec, WindowFilter};
use super::commands::arg;
use super::look::{self, int, text};
use super::{Reader, Tag, now_s};
use crate::mailbox::{Cmd, CmdError};

const ME: &str = "inbox.me/";
pub(super) const ME_TICK: Duration = Duration::from_mins(1);
const SHORT_CLEARS: [(&str, i64); 4] = [
    ("Never", 0),
    ("30 min", 1800),
    ("1 h", 3600),
    ("4 h", 14_400),
];
const DAYS_IN_A_WEEK: i64 = 7;
const TODAY: &str = "today";
const THIS_WEEK: &str = "week";
const TODAY_IN_THE_APPS_WORDS: &str = "Today";

#[derive(Default)]
pub(super) struct OwnStatus {
    topics: BTreeMap<String, String>,
    shown: BTreeMap<String, Value>,
    at: Option<Instant>,
    choices: BTreeMap<String, Vec<Value>>,
}

impl OwnStatus {
    pub(super) fn next_due(&self) -> Option<Instant> {
        self.at
    }

    pub(super) fn forget(&mut self, service: &str) {
        self.shown.remove(service);
        self.choices.remove(service);
    }
}

fn midnight_after(now: i64, days: i64, tz: &TimeZone) -> i64 {
    let Ok(at) = Timestamp::from_second(now) else {
        return now;
    };
    at.to_zoned(tz.clone())
        .date()
        .checked_add(Span::new().days(days))
        .ok()
        .and_then(|day| {
            tz.to_ambiguous_zoned(day.to_datetime(Time::midnight()))
                .compatible()
                .ok()
        })
        .map_or(now, |midnight| midnight.timestamp().as_second())
}

fn ends_at(ends: &str, now: i64, tz: &TimeZone) -> Option<i64> {
    let weekday = Timestamp::from_second(now).map_or(0, |at| {
        i64::from(at.to_zoned(tz.clone()).weekday().to_monday_zero_offset())
    });
    match ends {
        TODAY => Some(midnight_after(now, 1, tz)),
        THIS_WEEK => Some(midnight_after(now, DAYS_IN_A_WEEK - weekday, tz)),
        _ => None,
    }
}

fn clear_after(now: i64, tz: &TimeZone) -> Vec<Value> {
    let mut pills: Vec<Value> = SHORT_CLEARS
        .iter()
        .map(|(name, seconds)| json!({"name": name, "seconds": seconds, "ends": ""}))
        .collect();
    for (name, ends) in [("Today", TODAY), ("This week", THIS_WEEK)] {
        let seconds = ends_at(ends, now, tz).map_or(0, |at| at - now);
        pills.push(json!({"name": name, "seconds": seconds, "ends": ends}));
    }
    pills
}

fn presence_of(me: &Map<String, Value>, now: i64) -> Availability {
    let paused_until = int(me.get("paused_until"));
    let mut a = Availability::new();
    a.insert("presence".into(), text(me, "presence").into());
    a.insert("paused".into(), (paused_until > now).into());
    a.insert("paused_until".into(), paused_until.into());
    a
}

fn me_fields(me: &Map<String, Value>, now: i64, tz: &TimeZone) -> Map<String, Value> {
    let presence = presence_of(me, now);
    let (until, paused_until) = (int(me.get("until")), int(me.get("paused_until")));
    let until_line = if until > now {
        format!("until {}", availability::until_words(until, now, tz))
    } else {
        String::new()
    };
    let paused_line = if availability::paused_now(&presence, now) {
        format!(
            "Paused until {}",
            availability::until_words(paused_until, now, tz)
        )
    } else {
        String::new()
    };
    let fields = json!({
        "mark": availability::mark(&presence, now), "presence": text(me, "presence"),
        "away_by_hand": me.get("away_by_hand").cloned().unwrap_or(false.into()),
        "emoji": text(me, "emoji"), "emoji_file": text(me, "emoji_file"), "text": text(me, "text"),
        "until": until, "until_line": until_line, "paused_until": paused_until,
        "paused_line": paused_line, "name": text(me, "name"), "picture": text(me, "picture"),
    });
    fields.as_object().cloned().unwrap_or_default()
}

fn choice_rows(answer: Result<Value, BridgeError>, me: &Map<String, Value>) -> Vec<Value> {
    let rows = answer.ok().and_then(|v| v.as_array().cloned());
    rows.into_iter()
        .flatten()
        .filter_map(|choice| {
            let field = |i: usize| choice.get(i).and_then(Value::as_str).map(String::from);
            let emoji = field(0)?;
            let file = if emoji == text(me, "emoji") {
                text(me, "emoji_file")
            } else {
                ""
            };
            let clear = field(2)?;
            let ends = if clear == TODAY_IN_THE_APPS_WORDS {
                TODAY
            } else {
                ""
            };
            Some(
                json!({"emoji": emoji, "emoji_file": file, "text": field(1)?, "clear": clear,
                        "seconds": choice.get(3)?.as_i64()?, "ends": ends}),
            )
        })
        .collect()
}

fn own_call(cmd: &Cmd, now: i64, tz: &TimeZone) -> Result<(&'static str, Vec<Value>), CmdError> {
    match cmd.verb.as_str() {
        "inbox.set_presence" => {
            let away = flag(cmd, "away")
                .ok_or_else(|| CmdError::bad_request("away: true or false".into()))?;
            Ok(("SetPresence", vec![away.into()]))
        }
        "inbox.pause" => {
            let minutes = cmd
                .args
                .get("minutes")
                .and_then(Value::as_u64)
                .and_then(|minutes| u32::try_from(minutes).ok())
                .ok_or_else(|| CmdError::bad_request("minutes: a whole number".into()))?;
            Ok(("PauseNotifications", vec![minutes.into()]))
        }
        _ => {
            let seconds = cmd.args.get("seconds").and_then(Value::as_i64).unwrap_or(0);
            let until = ends_at(&arg(cmd, "ends"), now, tz).unwrap_or(if seconds > 0 {
                now + seconds
            } else {
                0
            });
            let args = vec![
                arg(cmd, "emoji").into(),
                arg(cmd, "text").into(),
                until.into(),
            ];
            Ok(("SetStatus", args))
        }
    }
}

impl Reader {
    pub(super) fn me_of(&self, service: &str) -> Option<Map<String, Value>> {
        self.daemons
            .get(service)?
            .service
            .props
            .get("Me")?
            .as_object()
            .filter(|me| !me.is_empty())
            .cloned()
    }

    pub(super) fn me_state(&self, service: &str) -> Value {
        let now = now_s();
        let me = self.me_of(service).unwrap_or_default();
        let mut state = me_fields(&me, now, &self.tz);
        let choices = self.own.choices.get(service).cloned().unwrap_or_default();
        state.insert("choices".into(), choices.into());
        state.insert("clear_after".into(), clear_after(now, &self.tz).into());
        Value::Object(state)
    }

    pub(super) fn you_row(&self, spec: &Spec) -> Option<Value> {
        let Spec::Window { view, filter, .. } = spec else {
            return None;
        };
        let listed = matches!(filter, WindowFilter::Everything | WindowFilter::Folder(_));
        if !listed || !look::app_of(view).availability {
            return None;
        }
        let me = self.me_of(view)?;
        let mut row = me_fields(&me, now_s(), &self.tz);
        row.insert("id".into(), "#me".into());
        row.insert("type".into(), "me".into());
        row.insert("service".into(), view.clone().into());
        Some(Value::Object(row))
    }

    pub(super) fn follow_me(&mut self, topic: &str, service: &str) {
        self.own
            .topics
            .insert(topic.to_string(), service.to_string());
        self.own.at.get_or_insert_with(|| Instant::now() + ME_TICK);
        self.ctx.state(topic, self.me_state(service));
        let tag = Tag::StatusChoices {
            service: service.to_string(),
        };
        self.ask(service, "StatusChoices", vec![], tag);
    }

    pub(super) fn leave_me(&mut self, topic: &str) {
        self.own.topics.remove(topic);
        if self.own.topics.is_empty() {
            self.own.at = None;
        }
    }

    pub(super) fn got_status_choices(&mut self, service: &str, answer: Result<Value, BridgeError>) {
        let me = self.me_of(service).unwrap_or_default();
        self.own
            .choices
            .insert(service.to_string(), choice_rows(answer, &me));
        self.publish_me(service);
        self.ask_emoji_files(service);
    }

    pub(super) fn ask_emoji_files(&self, service: &str) {
        let Some(choices) = self.own.choices.get(service) else {
            return;
        };
        let missing: BTreeSet<&str> = choices
            .iter()
            .filter(|choice| choice["emoji_file"] == "")
            .filter_map(|choice| choice["emoji"].as_str())
            .filter(|emoji| availability::is_custom(emoji))
            .collect();
        for name in missing {
            let tag = Tag::EmojiFile {
                service: service.to_string(),
                name: name.to_string(),
            };
            self.ask(service, "EmojiFile", vec![name.into()], tag);
        }
    }

    pub(super) fn got_emoji_file(
        &mut self,
        service: &str,
        name: &str,
        answer: Result<Value, BridgeError>,
    ) {
        let file = answer
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        if file.is_empty() {
            return;
        }
        let Some(choices) = self.own.choices.get_mut(service) else {
            return;
        };
        for choice in choices.iter_mut().filter(|choice| choice["emoji"] == name) {
            choice["emoji_file"] = file.clone().into();
        }
        self.publish_me(service);
    }

    pub(super) fn publish_me(&self, service: &str) {
        for (topic, of) in &self.own.topics {
            if of == service {
                self.ctx.state(topic, self.me_state(service));
            }
        }
    }

    pub(super) fn me_tick(&mut self, now: Instant) {
        if self.own.at.is_none_or(|at| at > now) {
            return;
        }
        self.own.at = Some(now + ME_TICK);
        self.publish_every_me();
    }

    pub(super) fn publish_every_me(&self) {
        for (topic, service) in &self.own.topics {
            self.ctx.state(topic, self.me_state(service));
        }
    }

    pub(super) fn me_follows(&mut self, service: &str) {
        let me = self.me_of(service).map(Value::Object);
        if self.own.shown.get(service) == me.as_ref() {
            return;
        }
        match me {
            Some(me) => self.own.shown.insert(service.to_string(), me),
            None => self.own.shown.remove(service),
        };
        self.publish_me(service);
        let own_views: Vec<String> = self
            .views
            .iter()
            .filter(|(_, v)| matches!(&v.spec, Spec::Window { view, .. } if view == service))
            .map(|(topic, _)| topic.clone())
            .collect();
        for topic in own_views {
            self.publish_view(&topic);
        }
    }

    pub(super) fn set_own(&self, cmd: Cmd) {
        if let Err(refused) = self.ctx.acting() {
            return cmd.reply.err(refused);
        }
        let service = arg(&cmd, "service");
        if !flag(&cmd, "all").unwrap_or(false) && !look::app_of(&service).availability {
            let app = look::app_name(&service);
            return cmd.reply.err(CmdError::unavailable(format!("{app} can't")));
        }
        let (method, args) = match own_call(&cmd, now_s(), &self.tz) {
            Ok(call) => call,
            Err(refusal) => return cmd.reply.err(refusal),
        };
        let services = if flag(&cmd, "all").unwrap_or(false) {
            self.connected_names()
                .into_iter()
                .filter(|name| look::app_of(name).availability)
                .collect()
        } else {
            vec![service]
        };
        let buses: Vec<String> = services.iter().filter_map(|s| self.bus_of(s)).collect();
        if buses.is_empty() {
            return cmd
                .reply
                .err(CmdError::not_found("no such inbox service is there".into()));
        }
        let conn = self.conn.clone();
        self.ctx.spawn(async move {
            let mut failed = None;
            for bus in buses {
                if let Err(why) = bridge::call_json(&conn, &bus, method, &args).await {
                    failed.get_or_insert(why);
                }
            }
            match failed {
                None => cmd.reply.ok(json!({"result": null})),
                Some(why) => cmd.reply.err(CmdError::new("failed", why.to_string())),
            }
        });
    }
}

pub(super) fn me_topic_service(topic: &str) -> Option<&str> {
    topic.strip_prefix(ME).filter(|service| !service.is_empty())
}

#[cfg(test)]
mod tests;
