use std::future;
use std::time::Duration;

use serde_json::Value;

use super::TOPIC;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::theme::settings_file::{Entry, IDLE_ONCE_LOCKED};
use crate::util::behind::is_behind;
use crate::util::wayland::input_use::{Heeding, InputUse, InputUseWatch};

const SESSION_TOPIC: &str = "session";
const AWAKE_TOPIC: &str = "power.awake";
const AT_THE_USUAL_TIME: i64 = 0;
const AFTER_CHOICES: [i64; 4] = [30, 60, 300, AT_THE_USUAL_TIME];
const DEFAULT_AFTER: i64 = 30;

#[must_use]
pub(super) fn in_effect(saved: Option<i64>) -> i64 {
    saved
        .filter(|after| AFTER_CHOICES.contains(after))
        .unwrap_or(DEFAULT_AFTER)
}

pub(super) fn entry(asked: &Value) -> Result<Entry, CmdError> {
    asked
        .as_i64()
        .filter(|after| AFTER_CHOICES.contains(after))
        .map(Entry::Integer)
        .ok_or_else(|| {
            CmdError::bad_request(format!("{IDLE_ONCE_LOCKED}: one of {AFTER_CHOICES:?}"))
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Away {
    Asleep,
    Behind,
}

impl Away {
    fn now(hub: &Hub, session: &Value) -> Option<Away> {
        if is_behind(hub) {
            Some(Away::Behind)
        } else if session["sleeping"] == true {
            Some(Away::Asleep)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Lock {
    on: bool,
    away: Option<Away>,
    resumed_at_ms: Option<i64>,
    kept_awake: bool,
    after: Option<Duration>,
}

impl Lock {
    fn now(hub: &Hub) -> Lock {
        let session = hub.get(SESSION_TOPIC).unwrap_or_default();
        let awake = hub.get(AWAKE_TOPIC).unwrap_or_default();
        let after = hub
            .get(TOPIC)
            .and_then(|idle| idle[IDLE_ONCE_LOCKED].as_u64());
        Lock {
            on: session["compositor_locked"] == true,
            away: Away::now(hub, &session),
            resumed_at_ms: session["resumed"].as_i64(),
            kept_awake: awake["on"] == true,
            after: after.filter(|&after| after > 0).map(Duration::from_secs),
        }
    }

    fn darkens_after(self) -> Option<Duration> {
        self.after
            .filter(|_| self.on && self.away.is_none() && !self.kept_awake)
    }

    fn unlocked_since(self, before: Lock) -> bool {
        before.on && !self.on
    }

    fn lights_after(self, before: Lock) -> bool {
        self.away != Some(Away::Behind) && self.unlocked_since(before)
    }

    fn others_light_since(self, before: Lock) -> bool {
        let in_front_again = before.away == Some(Away::Behind) && self.away.is_none();
        in_front_again || self.resumed_since(before)
    }

    fn resumed_since(self, before: Lock) -> bool {
        self.resumed_at_ms.is_some() && self.resumed_at_ms != before.resumed_at_ms
    }
}

fn watch_for(lock: Lock) -> Option<InputUseWatch> {
    lock.darkens_after()
        .map(|after| InputUseWatch::start(after, Heeding::Inhibitors))
}

async fn next_use(watch: Option<&mut InputUseWatch>) -> InputUse {
    match watch {
        Some(watch) => watch.changed().await,
        None => future::pending().await,
    }
}

pub(super) async fn darken_the_lock(ctx: Ctx) {
    let mut heard = ctx.hub.follow(&[SESSION_TOPIC, AWAKE_TOPIC, TOPIC]);
    let mut lock = Lock::now(&ctx.hub);
    let mut watch = watch_for(lock);
    let mut dark = false;
    loop {
        tokio::select! {
            _ = heard.changed_topics() => {
                let before = lock;
                lock = Lock::now(&ctx.hub);
                let watched_anew = lock.darkens_after() != before.darkens_after();
                if watched_anew {
                    watch = watch_for(lock);
                }
                if lock.others_light_since(before) {
                    dark = false;
                }
                if lock.lights_after(before) || (dark && watched_anew && lock.away.is_none()) {
                    lit().await;
                    dark = false;
                }
            }
            input = next_use(watch.as_mut()) => match input {
                InputUse::Resting => {
                    darkened().await;
                    dark = true;
                }
                InputUse::InUse if dark => {
                    lit().await;
                    dark = false;
                }
                InputUse::InUse | InputUse::Unknown => {}
            },
        }
    }
}

async fn darkened() {
    if let Err(error) = socket::darken_screens().await {
        log::warn!("idle: turning the locked screen off: {error}");
    }
}

async fn lit() {
    if let Err(error) = socket::light_screens().await {
        log::warn!("idle: turning the screen back on: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCKED: Lock = Lock {
        on: true,
        away: None,
        resumed_at_ms: None,
        kept_awake: false,
        after: Some(Duration::from_secs(30)),
    };

    #[test]
    fn only_a_lock_nobody_keeps_lit_darkens() {
        assert_eq!(LOCKED.darkens_after(), LOCKED.after);
        for lit in [
            Lock {
                on: false,
                ..LOCKED
            },
            Lock {
                away: Some(Away::Asleep),
                ..LOCKED
            },
            Lock {
                away: Some(Away::Behind),
                ..LOCKED
            },
            Lock {
                kept_awake: true,
                ..LOCKED
            },
            Lock {
                after: None,
                ..LOCKED
            },
        ] {
            assert_eq!(lit.darkens_after(), None, "{lit:?}");
        }
    }

    #[test]
    fn unlocking_and_resuming_are_told_apart() {
        let unlocked = Lock {
            on: false,
            ..LOCKED
        };
        let resumed = Lock {
            resumed_at_ms: Some(1),
            ..LOCKED
        };
        assert!(unlocked.unlocked_since(LOCKED));
        assert!(!LOCKED.unlocked_since(unlocked));
        assert!(resumed.resumed_since(LOCKED));
        assert!(!resumed.resumed_since(resumed));
        assert!(!LOCKED.resumed_since(resumed), "a session told anew");
    }

    #[test]
    fn behind_another_desktop_nothing_lights_the_screens() {
        let behind = Lock {
            away: Some(Away::Behind),
            ..LOCKED
        };
        let unlocked_behind = Lock {
            on: false,
            ..behind
        };
        assert!(!behind.lights_after(LOCKED));
        assert!(!unlocked_behind.lights_after(behind));
        assert!(LOCKED.others_light_since(behind));
        assert!(!behind.others_light_since(LOCKED));
    }

    #[test]
    fn unsaved_or_off_the_list_is_half_a_minute() {
        assert_eq!(in_effect(None), 30);
        assert_eq!(in_effect(Some(7)), 30);
        assert_eq!(in_effect(Some(AT_THE_USUAL_TIME)), AT_THE_USUAL_TIME);
    }

    #[test]
    fn only_an_offered_time_is_taken() {
        assert!(entry(&serde_json::json!(60)).is_ok());
        for wrong in [serde_json::json!(45), serde_json::json!("60")] {
            assert_eq!(entry(&wrong).unwrap_err().code, "bad_request");
        }
    }
}
