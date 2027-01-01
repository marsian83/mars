use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use mars_ext::util::age;
use mars_ext::util::date_words;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time;

const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
const ASK: &str = r#"{"type":"control_request","request_id":"1","request":{"subtype":"get_usage","skip_behaviors":true}}"#;
const WARNING_PERCENT: f64 = 75.0;
const CRITICAL_PERCENT: f64 = 90.0;
const FULL_PERCENT: f64 = 100.0;
const WEEK_S: f64 = 7.0 * 86400.0;
const DAY_S: f64 = 86400.0;
const SESSION_LIMIT: &str = "5-hour limit";

#[derive(Clone, Debug, PartialEq)]
struct Limit {
    name: String,
    percent: f64,
    resets_at: Option<f64>,
    weekly: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Usage {
    limits: Vec<Limit>,
    warning: f64,
    critical: f64,
}

pub(super) struct Clock {
    pub(super) zone: TimeZone,
    pub(super) hours24: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Normal,
    Warning,
    Critical,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Normal => "",
            Level::Warning => "warning",
            Level::Critical => "critical",
        }
    }
}

pub(super) async fn asked_of(claude: &Path, from: &Path) -> io::Result<Usage> {
    let mut child = Command::new(claude)
        .args(["-p", "--input-format", "stream-json"])
        .args(["--output-format", "stream-json", "--verbose"])
        .args(["--setting-sources", "", "--strict-mcp-config"])
        .arg("--no-session-persistence")
        .current_dir(from)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(ASK.as_bytes()).await?;
        stdin.write_all(b"\n").await?;
    }
    let output = time::timeout(ANSWERS_WITHIN, child.wait_with_output()).await??;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|message| message["type"] == "control_response")
        .and_then(|message| Usage::read(&message["response"]["response"]))
        .ok_or_else(|| io::Error::other("Claude Code's answer holds no usage"))
}

fn seconds(moment: &Value) -> Option<f64> {
    let moment: Timestamp = moment.as_str()?.parse().ok()?;
    Some(moment.as_duration().as_secs_f64())
}

fn limit(entry: &Value) -> Option<Limit> {
    let model = entry["scope"]["model"]["display_name"].as_str();
    let weekly = entry["group"] == "weekly";
    let name = match (weekly, model) {
        (true, Some(model)) => format!("Weekly {model} limit"),
        (true, None) => "Weekly limit".into(),
        (false, _) => SESSION_LIMIT.into(),
    };
    Some(Limit {
        name,
        percent: entry["percent"].as_f64()?,
        resets_at: seconds(&entry["resets_at"]),
        weekly,
    })
}

impl Usage {
    fn read(answer: &Value) -> Option<Usage> {
        let known = answer.get("rate_limits")?;
        let mut limits: Vec<Limit> = known["limits"]
            .as_array()
            .map_or_else(Vec::new, |all| all.iter().filter_map(limit).collect());
        if !limits.iter().any(|limit| !limit.weekly)
            && let Some(percent) = known["five_hour"]["utilization"].as_f64()
        {
            limits.push(Limit {
                name: SESSION_LIMIT.into(),
                percent,
                resets_at: seconds(&known["five_hour"]["resets_at"]),
                weekly: false,
            });
        }
        limits.sort_by_key(|limit| limit.weekly);
        let meter = &known["meter"];
        Some(Usage {
            limits,
            warning: meter["warning"].as_f64().unwrap_or(WARNING_PERCENT),
            critical: meter["critical"].as_f64().unwrap_or(CRITICAL_PERCENT),
        })
    }

    #[must_use]
    pub(super) fn next_reset(&self, now: f64) -> Option<f64> {
        self.limits
            .iter()
            .filter_map(|limit| limit.resets_at)
            .filter(|at| *at > now)
            .min_by(f64::total_cmp)
    }

    fn level(&self, percent: f64) -> Level {
        if percent >= self.critical {
            Level::Critical
        } else if percent >= self.warning {
            Level::Warning
        } else {
            Level::Normal
        }
    }

    #[must_use]
    pub(super) fn topic(&self, now: f64, age_s: f64, online: bool, clock: &Clock) -> Value {
        let current: Vec<&Limit> = self
            .limits
            .iter()
            .filter(|limit| limit.resets_at.is_none_or(|at| at > now))
            .collect();
        let highest = current
            .iter()
            .max_by(|a, b| a.percent.total_cmp(&b.percent));
        let level = highest.map_or(Level::Normal, |limit| self.level(limit.percent));
        let shown_in_bar = highest.filter(|_| level != Level::Normal);
        let rows: Vec<Value> = current
            .iter()
            .map(|limit| {
                json!({
                    "name": limit.name,
                    "share": limit.percent / FULL_PERCENT,
                    "used": used(limit.percent),
                    "level": self.level(limit.percent).name(),
                    "resets": limit.resets_at.map(|at| resets(at, now, clock)),
                    "week_gone": week_gone(limit, now),
                })
            })
            .collect();
        json!({
            "sub": highest.map_or_else(
                || "No limits to show".into(),
                |limit| format!("{}, {}", limit.name, used(limit.percent)),
            ),
            "tone": "",
            "share": highest.map(|limit| limit.percent / FULL_PERCENT),
            "level": level.name(),
            "bar": shown_in_bar.map(|limit| format!("{:.0}%", limit.percent)),
            "limits": rows,
            "note": note(&current, age_s, online),
        })
    }
}

fn used(percent: f64) -> String {
    format!("{percent:.0}% used")
}

fn week_gone(limit: &Limit, now: f64) -> Option<f64> {
    let resets_at = limit.resets_at.filter(|_| limit.weekly)?;
    Some((1.0 - (resets_at - now) / WEEK_S).clamp(0.0, 1.0))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a moment in this century in whole seconds fits an i64"
)]
fn resets(at: f64, now: f64, clock: &Clock) -> String {
    let left = at - now;
    if left < DAY_S {
        return format!("Resets in {}", age::duration(left));
    }
    let moment = Timestamp::from_second(at.round() as i64).unwrap_or_default();
    let moment = moment.to_zoned(clock.zone.clone());
    let time = moment.strftime(date_words::time_in(clock.hours24));
    format!("Resets {} {time}", moment.strftime("%a"))
}

fn note(limits: &[&Limit], age_s: f64, online: bool) -> String {
    let updated = age::ago(age_s);
    let updated = if online {
        format!("Updated {updated}.")
    } else {
        format!("Offline, last updated {updated}.")
    };
    if limits.iter().any(|limit| limit.weekly) {
        format!("The line shows how much of the week has passed. {updated}")
    } else {
        updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_S: f64 = 3600.0;

    fn answer() -> Value {
        json!({"rate_limits_available": true, "rate_limits": {
            "five_hour": null,
            "limits": [
                {"kind": "weekly_all", "group": "weekly", "percent": 66,
                 "resets_at": "2026-12-31T13:00:00+00:00", "scope": null},
                {"kind": "weekly_scoped", "group": "weekly", "percent": 92,
                 "resets_at": "2026-12-31T13:00:00+00:00",
                 "scope": {"model": {"id": null, "display_name": "Fable"}}},
            ],
            "meter": {"show_from": 70, "warning": 75, "critical": 90}}})
    }

    fn utc(hours24: bool) -> Clock {
        Clock {
            zone: TimeZone::UTC,
            hours24,
        }
    }

    fn at(moment: &str) -> f64 {
        seconds(&moment.into()).unwrap()
    }

    #[test]
    fn the_line_follows_the_week_from_its_own_reset() {
        let usage = Usage::read(&answer()).unwrap();
        let gone = |moment: &str| {
            let topic = usage.topic(at(moment), 0.0, true, &utc(true));
            topic["limits"][0]["week_gone"].as_f64().unwrap()
        };
        assert!(gone("2026-12-24T13:00:00Z") < 0.001);
        assert!((gone("2026-12-25T13:00:00Z") - 1.0 / 7.0).abs() < 0.001);
        assert!((gone("2026-12-28T01:00:00Z") - 0.5).abs() < 0.001);
    }

    #[test]
    fn the_highest_limit_is_named_and_reaches_the_bar() {
        let usage = Usage::read(&answer()).unwrap();
        let topic = usage.topic(at("2026-12-28T13:00:00Z"), 5.0, true, &utc(true));
        assert_eq!(topic["sub"], "Weekly Fable limit, 92% used");
        assert_eq!(topic["bar"], "92%");
        assert_eq!(topic["level"], "critical");
        assert_eq!(topic["limits"][0]["name"], "Weekly limit");
        assert_eq!(topic["limits"][0]["level"], "");
        assert_eq!(topic["limits"][0]["resets"], "Resets Thu 13:00");
    }

    #[test]
    fn the_reset_is_told_in_the_clock_people_chose() {
        let usage = Usage::read(&answer()).unwrap();
        let topic = usage.topic(at("2026-12-28T13:00:00Z"), 5.0, true, &utc(false));
        assert_eq!(topic["limits"][0]["resets"], "Resets Thu 1:00 PM");
    }

    #[test]
    fn a_limit_past_its_reset_says_nothing() {
        let usage = Usage::read(&answer()).unwrap();
        let after = at("2026-12-31T13:00:01Z");
        let topic = usage.topic(after, 0.0, true, &utc(true));
        assert_eq!(topic["limits"], json!([]));
        assert_eq!(topic["bar"], Value::Null);
        assert_eq!(usage.next_reset(after), None);
    }

    #[test]
    fn the_5_hour_limit_is_read_from_either_place() {
        let mut answer = answer();
        answer["rate_limits"]["five_hour"] =
            json!({"utilization": 24, "resets_at": "2026-12-28T16:05:00+00:00"});
        let usage = Usage::read(&answer).unwrap();
        let now = at("2026-12-28T13:00:00Z");
        let topic = usage.topic(now, 0.0, true, &utc(true));
        assert_eq!(topic["limits"][0]["name"], "5-hour limit");
        assert_eq!(topic["limits"][0]["resets"], "Resets in 3 h 5 min");
        assert_eq!(topic["limits"][0]["week_gone"], Value::Null);
        assert_eq!(usage.next_reset(now), Some(now + 3.0 * HOUR_S + 300.0));
    }

    #[test]
    fn an_account_without_a_plan_has_no_limits() {
        let usage = Usage::read(&json!({"rate_limits_available": false, "rate_limits": null}));
        let topic = usage.unwrap().topic(0.0, 0.0, true, &utc(true));
        assert_eq!(topic["sub"], "No limits to show");
        assert_eq!(topic["note"], "Updated just now.");
    }
}
