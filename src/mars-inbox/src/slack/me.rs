use crate::clock::unix_now;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use chrono::{Local, TimeZone};
use log::{debug, warn};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::api::is_code;
use super::availability::{self, Dnd};
use super::{Sl, reactions};
use crate::file_name::write_whole;

const RECENT: usize = 5;
const TODAY: &str = "Today";
const NEVER: &str = "Don't clear";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Recent {
    pub emoji: String,
    pub text: String,
    pub clear: String,
    pub seconds: i64,
}

const SLACKS_OWN: [(&str, &str, &str, i64); 5] = [
    ("🗓️", "In a meeting", "1 hour", 3600),
    ("🚌", "Commuting", "30 minutes", 1800),
    ("🤒", "Out sick", TODAY, 0),
    ("🌴", "Vacationing", NEVER, 0),
    ("🏡", "Working remotely", TODAY, 0),
];

fn end_of_today(now: i64) -> i64 {
    let Some(today) = Local.timestamp_opt(now, 0).single() else {
        return now;
    };
    today
        .date_naive()
        .succ_opt()
        .and_then(|tomorrow| tomorrow.and_hms_opt(0, 0, 0))
        .and_then(|midnight| Local.from_local_datetime(&midnight).earliest())
        .map_or(now, |midnight| midnight.timestamp())
}

pub(super) fn clear_words(until: i64, now: i64) -> (String, i64) {
    if until <= 0 {
        return (NEVER.to_string(), 0);
    }
    if (until - end_of_today(now)).abs() <= 60 {
        return (TODAY.to_string(), until - now);
    }
    let minutes = ((until - now).max(60) + 30) / 60;
    let words = match (minutes / 60, minutes % 60) {
        (0, 1) => "1 minute".to_string(),
        (0, m) => format!("{m} minutes"),
        (1, 0) => "1 hour".to_string(),
        (h, 0) => format!("{h} hours"),
        (h, m) => format!("{h} h {m} min"),
    };
    (words, minutes * 60)
}

pub(super) fn choices(recent: &[Recent], now: i64) -> Vec<(String, String, String, i64)> {
    let seconds = |clear: &str, seconds: i64| {
        if clear == TODAY {
            end_of_today(now) - now
        } else {
            seconds
        }
    };
    let mut out: Vec<(String, String, String, i64)> = SLACKS_OWN
        .iter()
        .map(|(emoji, text, clear, s)| {
            (
                emoji.to_string(),
                text.to_string(),
                clear.to_string(),
                seconds(clear, *s),
            )
        })
        .collect();
    for kept in recent {
        if !out
            .iter()
            .any(|(emoji, text, _, _)| *emoji == kept.emoji && *text == kept.text)
        {
            out.push((
                kept.emoji.clone(),
                kept.text.clone(),
                kept.clear.clone(),
                seconds(&kept.clear, kept.seconds),
            ));
        }
    }
    out
}

fn recent_file(state_dir: &Path) -> std::path::PathBuf {
    state_dir.join("statuses.json")
}

pub(super) fn recent(state_dir: &Path) -> Vec<Recent> {
    std::fs::read_to_string(recent_file(state_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn remember(state_dir: &Path, status: Recent) {
    let mut kept = recent(state_dir);
    kept.retain(|r| !(r.emoji == status.emoji && r.text == status.text));
    kept.insert(0, status);
    kept.truncate(RECENT);
    let text = serde_json::to_string(&kept).unwrap_or_default();
    if let Err(e) = write_whole(&recent_file(state_dir), text.as_bytes()) {
        warn!("keeping your statuses: {e}");
    }
}

pub(super) async fn load_presence(sl: &Arc<Sl>) -> bool {
    let Ok(api) = sl.api() else { return false };
    match api.call("users.getPresence", &[]).await {
        Ok(answer) => {
            availability::set_away_by_hand(
                sl,
                answer
                    .get("manual_away")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            );
            availability::set_own_presence(
                sl,
                answer
                    .get("presence")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            );
            availability::changed(sl, &sl.me_id()).await;
            true
        }
        Err(e) => {
            debug!("users.getPresence: {e:#}");
            false
        }
    }
}

pub(super) async fn load(sl: &Arc<Sl>, boot_dnd: Option<&Value>) {
    let Ok(api) = sl.api() else { return };
    load_presence(sl).await;
    let dnd = match boot_dnd {
        Some(dnd) => Some(Dnd::of(dnd)),
        None => match api.call("dnd.info", &[]).await {
            Ok(answer) => Some(Dnd::of(&answer)),
            Err(e) => {
                debug!("dnd.info: {e:#}");
                None
            }
        },
    };
    let me = sl.me_id();
    match dnd {
        Some(dnd) => availability::set_dnd(sl, &me, dnd).await,
        None => availability::changed(sl, &me).await,
    }
}

pub(super) async fn set_presence(sl: &Arc<Sl>, away: bool) -> Result<()> {
    sl.api()?
        .call(
            "users.setPresence",
            &[("presence", if away { "away" } else { "auto" })],
        )
        .await?;
    availability::set_away_by_hand(sl, away);
    availability::changed(sl, &sl.me_id()).await;
    if !away {
        super::activity::tickle(sl);
    }
    Ok(())
}

pub(super) async fn pause(sl: &Arc<Sl>, minutes: u32) -> Result<()> {
    let api = sl.api()?;
    let me = sl.me_id();
    let mut dnd = availability::dnd_of(sl, &me);
    if minutes > 0 {
        let answer = api
            .call("dnd.setSnooze", &[("num_minutes", &minutes.to_string())])
            .await?;
        let until = match Dnd::of(&answer).snoozed_until {
            0 => unix_now() + i64::from(minutes) * 60,
            until => until,
        };
        dnd.snoozed_until = until;
    } else {
        let at = unix_now();
        if dnd.snoozed_until > at || !dnd.scheduled_now(at) {
            match api.call("dnd.endSnooze", &[]).await {
                Ok(answer) if answer.get("dnd_enabled").is_some() => {
                    dnd = Dnd {
                        snoozed_until: 0,
                        ..Dnd::of(&answer)
                    }
                }
                Ok(_) => dnd.snoozed_until = 0,
                Err(e) if is_code(&e, "snooze_not_active") => dnd.snoozed_until = 0,
                Err(e) => return Err(e),
            }
        }
        if dnd.scheduled_now(at) {
            api.call("dnd.endDnd", &[]).await?;
            dnd = match api.call("dnd.info", &[]).await {
                Ok(answer) => Dnd {
                    snoozed_until: 0,
                    ..Dnd::of(&answer)
                },
                Err(e) => {
                    debug!("dnd.info: {e:#}");
                    Dnd { to: at, ..dnd }
                }
            };
        }
    }
    availability::set_dnd(sl, &me, dnd).await;
    Ok(())
}

pub(super) async fn set_status(sl: &Arc<Sl>, emoji: &str, text: &str, until: i64) -> Result<()> {
    let name = match emoji.trim() {
        "" => String::new(),
        given => {
            reactions::name_for(given).ok_or_else(|| anyhow!("Slack has no name for {given}"))?
        }
    };
    let slack_emoji = if name.is_empty() {
        String::new()
    } else {
        format!(":{name}:")
    };
    let until = until.max(0);
    let profile = json!({"status_text": text.trim(), "status_emoji": slack_emoji, "status_expiration": until});
    sl.api()?
        .call("users.profile.set", &[("profile", &profile.to_string())])
        .await?;
    let me = sl.me_id();
    sl.people.set_status(&me, &slack_emoji, text.trim(), until);
    if !slack_emoji.is_empty() || !text.trim().is_empty() {
        let at = unix_now();
        let (clear, seconds) = clear_words(until, at);
        remember(
            &sl.state_dir,
            Recent {
                emoji: emoji.trim().to_string(),
                text: text.trim().to_string(),
                clear,
                seconds,
            },
        );
    }
    availability::changed(sl, &me).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_a_status_clears_in_words() {
        let now = 1_700_000_000;
        assert_eq!(clear_words(0, now), (NEVER.to_string(), 0));
        assert_eq!(
            clear_words(now + 1800, now),
            ("30 minutes".to_string(), 1800)
        );
        assert_eq!(clear_words(now + 40, now), ("1 minute".to_string(), 60));
        assert_eq!(clear_words(now + 3600, now), ("1 hour".to_string(), 3600));
        assert_eq!(clear_words(now + 4 * 3600 + 5, now).0, "4 hours");
        assert_eq!(clear_words(now + 5400, now).0, "1 h 30 min");
        let midnight = end_of_today(now);
        assert!(midnight > now && midnight - now <= 86_400 + 3600);
        assert_eq!(
            clear_words(midnight, now),
            (TODAY.to_string(), midnight - now)
        );
    }

    #[test]
    fn slacks_statuses_then_yours() {
        let now = 1_700_000_000;
        let mine = [
            Recent {
                emoji: ":partyparrot:".into(),
                text: "Shipping".into(),
                clear: "1 hour".into(),
                seconds: 3600,
            },
            Recent {
                emoji: "🚌".into(),
                text: "Commuting".into(),
                clear: "1 hour".into(),
                seconds: 3600,
            },
            Recent {
                emoji: "🎧".into(),
                text: "Focus".into(),
                clear: TODAY.into(),
                seconds: 10,
            },
        ];
        let offered = choices(&mine, now);
        assert_eq!(offered.len(), 7);
        assert_eq!(
            offered[0],
            (
                "🗓️".to_string(),
                "In a meeting".to_string(),
                "1 hour".to_string(),
                3600
            )
        );
        assert_eq!(
            offered[3],
            (
                "🌴".to_string(),
                "Vacationing".to_string(),
                NEVER.to_string(),
                0
            )
        );
        assert_eq!(offered[2].3, end_of_today(now) - now);
        assert_eq!(offered[5].1, "Shipping");
        assert_eq!(
            offered[6],
            (
                "🎧".to_string(),
                "Focus".to_string(),
                TODAY.to_string(),
                end_of_today(now) - now
            )
        );
    }

    #[test]
    fn the_statuses_you_set_are_kept_newest_first() {
        let dir =
            std::env::temp_dir().join(format!("mars-inbox-slack-statuses-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..7 {
            remember(
                &dir,
                Recent {
                    emoji: "🎧".into(),
                    text: format!("Focus {n}"),
                    clear: NEVER.into(),
                    seconds: 0,
                },
            );
        }
        remember(
            &dir,
            Recent {
                emoji: "🎧".into(),
                text: "Focus 3".into(),
                clear: "1 hour".into(),
                seconds: 3600,
            },
        );
        let kept = recent(&dir);
        assert_eq!(
            kept.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            ["Focus 3", "Focus 6", "Focus 5", "Focus 4", "Focus 2"]
        );
        assert_eq!(kept[0].seconds, 3600);
        std::fs::remove_dir_all(&dir).ok();
    }
}
