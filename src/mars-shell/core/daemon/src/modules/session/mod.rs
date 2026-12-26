mod lock_notifier;
mod paused_units;
mod restart;
#[cfg(test)]
mod restart_tests;
mod seat;
mod used;

use std::io::ErrorKind;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

use futures_util::StreamExt;
use mars_core_proto::Kind;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use zbus::MatchRule;
use zbus::MessageStream;
use zbus::match_rule::Builder as MatchRuleBuilder;
use zbus::message::Type as MessageType;

use crate::hub::Shown;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::DEFAULT_COMMAND_TIMEOUT;
use crate::module::Module;
use crate::util::behind::BEHIND;
use crate::util::login_session::LOGIND;
use crate::util::login_session::LOGIND_PATH;
use crate::util::login_session::MANAGER;
use crate::util::now_ms;
use crate::util::send_if_listening;
use crate::util::spawn_detached;
use crate::util::wayland;
use restart::Restart;

const TOPIC: &str = "session";
const LOCK_SCREEN: &str = "mars-screen-lock";
const AT_ONCE: &str = "now";
const FOLLOW_AGAIN_AFTER: Duration = Duration::from_secs(5);
const LOCKS_AGAIN_AFTER: Duration = Duration::from_secs(10);
const ASK_NOTIFIER_AGAIN_AFTER: Duration = Duration::from_mins(5);
const QUEUED_SIGNALS: usize = 16;
const ACTIONS: [(&str, &str, &[&str]); 5] = [
    ("session.lock", LOCK_SCREEN, &[]),
    ("session.sleep", "mars-sleep", &[]),
    ("session.logout", "uwsm", &["stop"]),
    ("session.poweroff", "systemctl", &["poweroff"]),
    ("session.hibernate", "systemctl", &["hibernate"]),
];

pub struct Session;

impl Module for Session {
    fn id(&self) -> &'static str {
        "session"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (TOPIC.into(), Kind::State),
            ("session.events".into(), Kind::Events),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        Restart::asked_by(verb)
            .is_none()
            .then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { run(ctx).await })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LockSource {
    Notifier,
    None,
}

impl LockSource {
    fn as_str(self) -> &'static str {
        match self {
            LockSource::Notifier => "notifier",
            LockSource::None => "none",
        }
    }
}

enum Change {
    CompositorLocked(bool),
    LockSource(LockSource),
    Sleeping(bool),
    Behind(bool),
}

#[derive(Debug, Clone, Copy)]
struct SessionState {
    compositor_locked: Option<bool>,
    lock_source: LockSource,
    sleeping: bool,
    behind: Option<bool>,
    resumed_at_ms: Option<i64>,
}

impl SessionState {
    fn left_open(self) -> bool {
        self.behind == Some(true) && self.compositor_locked == Some(false)
    }

    fn to_json(self, locker_shows_lock: bool) -> Value {
        let compositor_locked = self.compositor_locked.unwrap_or(false);
        let mut state = json!({
            "ready": true,
            "locked": compositor_locked || locker_shows_lock,
            "compositor_locked": compositor_locked,
            "sleeping": self.sleeping,
            BEHIND: self.behind.unwrap_or(false),
            "compositor": self.lock_source.as_str(),
        });
        if let Some(resumed_at_ms) = self.resumed_at_ms {
            state["resumed"] = resumed_at_ms.into();
        }
        state
    }
}

async fn follow_compositor(changes: UnboundedSender<Change>) {
    loop {
        send_if_listening(&changes, Change::LockSource(LockSource::Notifier));
        let followed = lock_notifier::follow(|locked| {
            send_if_listening(&changes, Change::CompositorLocked(locked));
        })
        .await;
        send_if_listening(&changes, Change::LockSource(LockSource::None));
        send_if_listening(&changes, Change::CompositorLocked(false));
        let wait = match &followed {
            Err(error) if error.kind() == ErrorKind::NotFound && wayland::socket().is_none() => {
                log::info!("session: no Wayland display: locked only from a locker of core's");
                return;
            }
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                log::warn!("session: {error}: locked only from a locker of core's");
                ASK_NOTIFIER_AGAIN_AFTER
            }
            Err(error) => {
                log::warn!("session: the compositor's lock state: {error}");
                FOLLOW_AGAIN_AFTER
            }
            Ok(()) => FOLLOW_AGAIN_AFTER,
        };
        if changes.is_closed() {
            return;
        }
        tokio::time::sleep(wait).await;
    }
}

async fn prepare_for_sleep_signals() -> zbus::Result<MessageStream> {
    let connection = crate::util::objmgr::system_bus().await?;
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(LOGIND)?
        .interface(MANAGER)?
        .member("PrepareForSleep")?
        .path(LOGIND_PATH)
        .map(MatchRuleBuilder::build)?;
    MessageStream::for_match_rule(rule, &connection, Some(QUEUED_SIGNALS)).await
}

async fn follow_logind(changes: UnboundedSender<Change>) {
    let mut signals = match prepare_for_sleep_signals().await {
        Ok(signals) => signals,
        Err(error) => {
            log::warn!("session: logind's sleep signals ({error}): sleep and resume aren't seen");
            return;
        }
    };
    while let Some(Ok(message)) = signals.next().await {
        let Ok((going_to_sleep,)) = message.body().deserialize::<(bool,)>() else {
            continue;
        };
        if changes.send(Change::Sleeping(going_to_sleep)).is_err() {
            return;
        }
    }
}

async fn follow_seat(changes: UnboundedSender<Change>) {
    while !changes.is_closed() {
        let followed = seat::follow(|behind| {
            send_if_listening(&changes, Change::Behind(behind));
        })
        .await;
        if let Err(error) = followed {
            log::warn!("session: whose desktop is in front isn't followed: {error}");
        }
        tokio::time::sleep(FOLLOW_AGAIN_AFTER).await;
    }
}

async fn lock_what_is_left_open(mut left_open: watch::Receiver<bool>) {
    loop {
        let now = *left_open.borrow_and_update();
        if now && let Err(error) = act(LOCK_SCREEN, &[AT_ONCE]) {
            log::warn!("session: locking what is left behind: {}", error.msg);
        }
        if !seat::changed_or_due(&mut left_open, now.then_some(LOCKS_AGAIN_AFTER)).await {
            return;
        }
    }
}

struct Told {
    locked: watch::Sender<Option<bool>>,
    behind: watch::Sender<Option<bool>>,
    left_open: watch::Sender<bool>,
}

impl Told {
    fn started(ctx: &Ctx) -> Told {
        let (locked, locked_rx) = watch::channel(None);
        let (behind, behind_rx) = watch::channel(None);
        ctx.spawn(seat::tell_locked(locked_rx));
        let record = ctx.opts.dir.join(paused_units::RECORD);
        ctx.spawn(paused_units::follow(record, behind_rx));
        let (left_open, left_open_rx) = watch::channel(false);
        ctx.spawn(lock_what_is_left_open(left_open_rx));
        Told {
            locked,
            behind,
            left_open,
        }
    }

    fn follow(&self, now: SessionState) {
        tell(&self.locked, now.compositor_locked);
        tell(&self.behind, now.behind);
        tell(&self.left_open, now.left_open());
    }
}

fn tell<T: PartialEq>(teller: &watch::Sender<T>, now: T) {
    teller.send_if_modified(|told| {
        let changed = *told != now;
        *told = now;
        changed
    });
}

fn locker_shows_lock(shown: &watch::Receiver<Shown>) -> bool {
    shown.borrow().contains("lock")
}

fn act(name: &str, args: &[&str]) -> Result<(), CmdError> {
    let mut command = Command::new(name);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    spawn_detached(command).map_err(|error| CmdError::unavailable(format!("{name}: {error}")))
}

fn answer(ctx: &Ctx, cmd: Cmd) {
    if let Some(restart) = Restart::asked_by(&cmd.verb) {
        return match ctx.acting() {
            Ok(()) => answer_once_restarting(ctx, restart, cmd),
            Err(error) => cmd.reply.err(error),
        };
    }
    let reply = match ACTIONS.iter().find(|(verb, ..)| *verb == cmd.verb) {
        Some((_, name, args)) => ctx
            .acting()
            .and_then(|()| act(name, args))
            .map(|()| json!({})),
        None => Err(CmdError::unknown(format!("no command {}", cmd.verb))),
    };
    cmd.reply.send(reply);
}

fn answer_once_restarting(ctx: &Ctx, restart: Restart, cmd: Cmd) {
    let reply = cmd.reply;
    ctx.spawn(async move {
        reply.send(restart.started().await.map(|()| json!({})));
    });
}

async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let (changes_tx, mut changes) = mpsc::unbounded_channel();
    ctx.spawn(follow_compositor(changes_tx.clone()));
    ctx.spawn(follow_logind(changes_tx.clone()));
    ctx.spawn(follow_seat(changes_tx));
    let told = (ctx.acting().is_ok() && ctx.reaches_the_session()).then(|| Told::started(&ctx));
    let mut shown = ctx.shown();
    let mut state = SessionState {
        compositor_locked: None,
        lock_source: LockSource::None,
        sleeping: false,
        behind: None,
        resumed_at_ms: None,
    };
    let mut followers_running = true;
    ctx.state(TOPIC, state.to_json(locker_shows_lock(&shown)));
    loop {
        tokio::select! {
            change = changes.recv(), if followers_running => {
                match change {
                    Some(Change::CompositorLocked(locked)) => state.compositor_locked = Some(locked),
                    Some(Change::LockSource(source)) => state.lock_source = source,
                    Some(Change::Behind(behind)) => state.behind = Some(behind),
                    Some(Change::Sleeping(going_to_sleep)) => {
                        state.sleeping = going_to_sleep;
                        if !going_to_sleep {
                            let resumed_at_ms = now_ms();
                            state.resumed_at_ms = Some(resumed_at_ms);
                            ctx.event("session.events", "session.resumed", json!({"ts": resumed_at_ms}));
                        }
                    }
                    None => followers_running = false,
                }
                if let Some(told) = &told {
                    told.follow(state);
                }
                ctx.state(TOPIC, state.to_json(locker_shows_lock(&shown)));
            }
            changed = shown.changed() => {
                changed?;
                ctx.state(TOPIC, state.to_json(locker_shows_lock(&shown)));
            }
            cmd = ctx.cmd() => answer(&ctx, cmd),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_desktop_known_to_be_behind_and_unlocked_was_left_open() {
        for (behind, compositor_locked, left_open) in [
            (Some(true), Some(false), true),
            (Some(true), Some(true), false),
            (Some(false), Some(false), false),
            (None, Some(false), false),
            (Some(true), None, false),
        ] {
            let state = SessionState {
                compositor_locked,
                lock_source: LockSource::Notifier,
                sleeping: false,
                behind,
                resumed_at_ms: None,
            };
            assert_eq!(state.left_open(), left_open, "{state:?}");
        }
    }
}
