use std::path::Path;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

use super::timers;
use super::timers::Pending;
use super::when;
use crate::util::date_words;

pub(super) const UNIT_PREFIX: &str = "mars-timer-";
pub(super) const SNOOZE_SECS: f64 = 5.0 * 60.0;
const LATE_AFTER_SECS: f64 = 60.0;
const RINGS_NO_SOONER_THAN_SECS: f64 = 1.0;
const MS_PER_SECOND: f64 = 1000.0;

pub(super) struct Wanted<'when> {
    pub kind: &'when str,
    pub label: &'when str,
    pub length: f64,
    pub due: f64,
}

pub(super) struct Ringing {
    pub kind: &'static str,
    pub name: String,
    pub body: String,
}

fn local(at: f64, tz: &TimeZone, format: &str) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "floored first, and every wall-clock second fits an i64"
    )]
    let second = at.floor() as i64;
    Timestamp::from_second(second)
        .map(|stamp| stamp.to_zoned(tz.clone()).strftime(format).to_string())
        .unwrap_or_default()
}

#[must_use]
pub(super) fn new_entry(wanted: &Wanted<'_>, now: f64) -> Value {
    let due = if wanted.length == 0.0 {
        wanted.due
    } else {
        now + wanted.length
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a wall clock in ms is positive and fits a u64; Python's int() cuts the same way"
    )]
    let id = (now * MS_PER_SECOND) as u64;
    json!({"id": format!("{id:x}"), "due": due, "kind": wanted.kind, "label": wanted.label,
           "length": wanted.length, "set": now})
}

#[must_use]
pub(super) fn unit_name(id: &str) -> String {
    format!("{UNIT_PREFIX}{id}")
}

#[must_use]
pub(super) fn ring_command(ctl: &Path, core_dir: &Path, verb: &str, args: &Value) -> Vec<String> {
    vec![
        ctl.to_string_lossy().into_owned(),
        "--dir".into(),
        core_dir.to_string_lossy().into_owned(),
        "call".into(),
        verb.into(),
        args.to_string(),
    ]
}

#[must_use]
pub(super) fn arm_argv(pending: &Pending, now: f64, tz: &TimeZone, runs: &[String]) -> Vec<String> {
    let rings_at = pending.due.max(now + RINGS_NO_SOONER_THAN_SECS);
    let due = local(rings_at, tz, "%Y-%m-%d %H:%M:%S");
    let name = if pending.label.is_empty() {
        timers::kind_name(&pending.kind)
    } else {
        &pending.label
    };
    let mut argv: Vec<String> = vec![
        "systemd-run".into(),
        "--user".into(),
        "--quiet".into(),
        "--collect".into(),
        format!("--unit={}", unit_name(&pending.id)),
        format!("--description={}: {name}", timers::kind_name(&pending.kind)),
        format!("--on-calendar={due}"),
        "--timer-property=AccuracySec=1s".into(),
        "--".into(),
    ];
    argv.extend_from_slice(runs);
    argv
}

#[must_use]
pub(super) fn ringing(pending: &Pending, now: f64, tz: &TimeZone) -> Ringing {
    let body = if now - pending.due > LATE_AFTER_SECS {
        format!("Was due {}", when::rings_text(pending.due, now, tz))
    } else if pending.kind == "timer" {
        format!(
            "{} timer, set at {}",
            when::length_text(pending.length),
            local(pending.set, tz, date_words::time())
        )
    } else {
        local(pending.due, tz, date_words::time())
    };
    Ringing {
        kind: timers::kind_name(&pending.kind),
        name: timers::title(pending),
        body,
    }
}

#[must_use]
pub(super) fn snooze_length(kind: &str) -> f64 {
    if kind == "timer" { SNOOZE_SECS } else { 0.0 }
}
