use std::collections::HashMap;
use std::collections::HashSet;
use std::env;
use std::io;
use std::path::PathBuf;
use std::process::Command as BlockingCommand;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::time::Duration;
use std::time::Instant;

use serde_json::Value;
use serde_json::json;
use thiserror::Error;
use tokio::process::Command;

use super::timer_file;
use super::timer_units;
use super::timer_units::Wanted;
use super::timers;
use super::timers::Pending;
use crate::args;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::util;
use crate::util::machine_zone::machine_zone;
use crate::util::xdg;

const URGENT: i64 = 2;
const RING_SOUND: &str = "alarm-clock-elapsed";
const SOUNDS_END_A_RING_AFTER: Duration = Duration::from_mins(2);
const CTL: &str = "mars-core-ctl";
const RING_KEY: &str = "mars-timer-";
pub(super) const RING_CLOSED: &str = "launcher.ring_closed";
const SNOOZE: &str = "snooze";
pub(super) const VERBS: [&str; 4] = [
    "launcher.set_timer",
    "launcher.cancel_timer",
    "launcher.ring",
    RING_CLOSED,
];

#[derive(Debug, Error)]
enum TimerError {
    #[error("{program}: {source}")]
    Run {
        program: &'static str,
        source: io::Error,
    },
    #[error("{0}")]
    NotArmed(String),
    #[error("timers.json: {0}")]
    File(io::Error),
}

#[must_use]
pub(super) fn timers_file() -> PathBuf {
    xdg::state().join("mars/timers.json")
}

fn kind_arg(args: &Value) -> Result<&str, CmdError> {
    let kind = args::text(args, "kind")?;
    match kind {
        "timer" | "reminder" | "alarm" => Ok(kind),
        _ => Err(CmdError::bad_request(
            "kind: timer, reminder or alarm".into(),
        )),
    }
}

fn spawn_quietly(program: &'static str, args: &[String]) -> Result<(), TimerError> {
    let mut command = BlockingCommand::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    util::spawn_detached(command).map_err(|source| TimerError::Run { program, source })
}

async fn on_file<T: Send + 'static>(
    change: impl FnOnce(PathBuf) -> io::Result<T> + Send + 'static,
) -> Result<T, TimerError> {
    tokio::task::spawn_blocking(move || change(timers_file()))
        .await
        .map_err(|e| TimerError::File(io::Error::other(e)))?
        .map_err(TimerError::File)
}

struct Ring {
    timer: Pending,
    since: Instant,
}

#[derive(Clone)]
pub(super) struct Timekeeper {
    hub: Hub,
    core_dir: PathBuf,
    ctl: PathBuf,
    ringing: Arc<Mutex<HashMap<String, Ring>>>,
}

impl Timekeeper {
    #[must_use]
    pub(super) fn new(hub: Hub, core_dir: PathBuf) -> Timekeeper {
        let ctl =
            env::current_exe().map_or_else(|_| PathBuf::from(CTL), |core| core.with_file_name(CTL));
        Timekeeper {
            hub,
            core_dir,
            ctl,
            ringing: Arc::default(),
        }
    }

    pub(super) async fn answer(&self, verb: &str, args: &Value) -> Result<Value, CmdError> {
        let done = match verb {
            "launcher.set_timer" => {
                let wanted = Wanted {
                    kind: kind_arg(args)?,
                    label: args::text(args, "label")?,
                    length: args["length"].as_f64().unwrap_or(0.0),
                    due: args["due"].as_f64().unwrap_or(0.0),
                };
                self.add_and_arm(&wanted).await
            }
            "launcher.cancel_timer" => self.cancel(args::text(args, "id")?).await,
            "launcher.ring" => self.ring(args::text(args, "id")?).await,
            _ => {
                let id = args::text(args, "key")?
                    .strip_prefix(RING_KEY)
                    .ok_or_else(|| CmdError::bad_request("key: a ringing timer's note".into()))?;
                self.ring_closed(id, args["answer"].as_str()).await
            }
        };
        done.map(|()| json!({}))
            .map_err(|e| CmdError::new("failed", e.to_string()))
    }

    async fn add_and_arm(&self, wanted: &Wanted<'_>) -> Result<(), TimerError> {
        let entry = timer_units::new_entry(wanted, util::now_s());
        let pending =
            timers::pending_of(&entry).expect("a new entry has an id, a due time and a kind");
        on_file(move |file| timer_file::add(&file, entry)).await?;
        self.arm(&pending).await
    }

    async fn arm(&self, pending: &Pending) -> Result<(), TimerError> {
        let runs = timer_units::ring_command(
            &self.ctl,
            &self.core_dir,
            "launcher.ring",
            &json!({"id": pending.id}),
        );
        let tz = machine_zone(&self.hub);
        let argv = timer_units::arm_argv(pending, util::now_s(), &tz, &runs);
        let (program, args) = argv
            .split_first()
            .expect("arm_argv starts with systemd-run");
        let done = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(|source| TimerError::Run {
                program: "systemd-run",
                source,
            })?;
        if done.status.success() {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&done.stderr).trim().to_string();
        let kind = timers::kind_name(&pending.kind);
        let name = if pending.label.is_empty() {
            kind
        } else {
            &pending.label
        };
        self.hub.tell(
            "notify",
            "notify.post",
            json!({
                "app": kind, "summary": format!("Couldn't set {name}"), "body": why,
                "said_to_others": {"summary": format!("Couldn't set {}", a_kind(kind))},
                "shows_in_quiet": true,
            }),
        );
        Err(TimerError::NotArmed(format!("couldn't set {name}: {why}")))
    }

    async fn cancel(&self, id: &str) -> Result<(), TimerError> {
        let taken = id.to_string();
        on_file(move |file| timer_file::take(&file, &taken)).await?;
        let unit = format!("{}.timer", timer_units::unit_name(id));
        spawn_quietly("systemctl", &["--user".into(), "stop".into(), unit])
    }

    async fn ring(&self, id: &str) -> Result<(), TimerError> {
        let started = id.to_string();
        let entry = on_file(move |file| timer_file::start_ringing(&file, &started)).await?;
        if let Some(pending) = entry.as_ref().and_then(timers::pending_of) {
            self.sound_and_show(pending).await;
        }
        Ok(())
    }

    async fn sound_and_show(&self, timer: Pending) {
        let rings_on = rings_on(&timer);
        let id = timer.id.clone();
        if self.rings().contains_key(&id) {
            return;
        }
        let ring = Ring {
            timer,
            since: Instant::now(),
        };
        self.rings().insert(id.clone(), ring);
        let verb = if rings_on {
            "sounds.ring"
        } else {
            "sounds.play"
        };
        if !self.hub.tell("sounds", verb, json!({"event": RING_SOUND})) {
            log::info!("launcher: no sounds module to ring with");
        }
        if !rings_on {
            self.hub
                .tell("accessibility", "accessibility.flash", json!({}));
        }
        self.show(&id).await;
    }

    async fn show(&self, id: &str) {
        let Some(timer) = self.rings().get(id).map(|ring| ring.timer.clone()) else {
            return;
        };
        let posted = self.hub.ask("notify.post", self.card(&timer)).await;
        if !matches!(posted, Ok(Ok(_))) {
            log::warn!("launcher: no notification yet for a timer that rings");
        }
    }

    pub(super) async fn show_all_again(&self) {
        let ringing: Vec<String> = self.rings().keys().cloned().collect();
        for id in ringing {
            self.show(&id).await;
        }
    }

    fn card(&self, timer: &Pending) -> Value {
        let shown = timer_units::ringing(timer, util::now_s(), &machine_zone(&self.hub));
        let mut actions = vec![json!([SNOOZE, "Snooze 5 min"])];
        if rings_on(timer) {
            actions.push(json!(["stop", "Stop"]));
        }
        json!({
            "app": shown.kind, "summary": shown.name, "body": shown.body,
            "icon": "alarm-symbolic", "urgency": URGENT, "suppress_sound": true,
            "flashes": false,
            "key": format!("{RING_KEY}{}", timer.id), "actions": actions, "closed_to": RING_CLOSED,
            "said_to_others": {"summary": shown.kind, "body": shown.body},
        })
    }

    fn rings(&self) -> MutexGuard<'_, HashMap<String, Ring>> {
        self.ringing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn ring_closed(&self, id: &str, answer: Option<&str>) -> Result<(), TimerError> {
        let Some(timer) = self.no_longer_rings(id) else {
            return Ok(());
        };
        let snoozed = if answer == Some(SNOOZE) {
            let again = Wanted {
                kind: &timer.kind,
                label: &timer.label,
                length: timer_units::snooze_length(&timer.kind),
                due: util::now_s() + timer_units::SNOOZE_SECS,
            };
            self.add_and_arm(&again).await
        } else {
            Ok(())
        };
        on_file(move |file| timer_file::take(&file, &timer.id)).await?;
        snoozed
    }

    fn no_longer_rings(&self, id: &str) -> Option<Pending> {
        let mut rings = self.rings();
        let closed = rings.remove(id)?;
        let another_is_heard = rings
            .values()
            .any(|ring| rings_on(&ring.timer) && ring.since.elapsed() < SOUNDS_END_A_RING_AFTER);
        if rings_on(&closed.timer) && !another_is_heard {
            let stop = json!({"event": RING_SOUND, "stop": true});
            self.hub.tell("sounds", "sounds.ring", stop);
        }
        Some(closed.timer)
    }

    pub(super) async fn rearm(&self) {
        let read = tokio::task::spawn_blocking(|| {
            let file = timers_file();
            (timers::still_ringing(&file), timers::load(&file))
        });
        let (ringing, pending) = read.await.unwrap_or_default();
        for timer in ringing {
            self.sound_and_show(timer).await;
        }
        if pending.is_empty() {
            return;
        }
        let alive = match alive_units().await {
            Ok(alive) => alive,
            Err(error) => {
                log::warn!("launcher: listing the timers: {error}");
                return;
            }
        };
        for timer in pending {
            let unit = format!("{}.timer", timer_units::unit_name(&timer.id));
            if alive.contains(&unit) {
                continue;
            }
            if let Err(error) = self.arm(&timer).await {
                log::warn!("launcher: setting a timer again: {error}");
            }
        }
    }
}

fn a_kind(kind: &str) -> &'static str {
    match kind {
        "Alarm" => "an alarm",
        "Reminder" => "a reminder",
        _ => "a timer",
    }
}

fn rings_on(timer: &Pending) -> bool {
    timers::kind_name(&timer.kind) != "Reminder"
}

async fn alive_units() -> Result<HashSet<String>, TimerError> {
    let pattern = format!("{}*.timer", timer_units::UNIT_PREFIX);
    let listed = Command::new("systemctl")
        .args(["--user", "list-units", "--all", "--plain", "--no-legend"])
        .arg(pattern)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await
        .map_err(|source| TimerError::Run {
            program: "systemctl",
            source,
        })?;
    let listed = String::from_utf8_lossy(&listed.stdout);
    Ok(listed
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(String::from)
        .collect())
}
