use std::collections::BTreeMap;
use std::env;
use std::io;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError, UNREACHABLE};
use crate::module::Ctx;
use crate::options::Profile;
use crate::util::helper::{Call, Helper, HelperError, Reply};

use super::firmware_naming::FirmwareNaming;
use super::firmware_waiting;
use super::{EVENTS, JOB, PAGE, RUN, STATE};

const PROGRAM: &str = "mars-store";
const STAND_IN_PROGRAM: &str = "MARS_STORE_PROGRAM";
const SERVE: &str = "serve";
const FOLLOW: &str = "follow";
const CATALOG: &str = "catalog";
const NETWORK: &str = "network";
const FIRMWARE: &str = "firmware";
const WATCH_FIRMWARE: &str = "watch_firmware";
const WATCH_AUR: &str = "watch_aur";
const KNOWN_CODES: [&str; 21] = [
    "auth_refused",
    "stale",
    "skipped",
    "busy",
    "firmware_failed",
    "power",
    "blocked",
    "download_failed",
    "build_failed",
    "no_space",
    "conflict",
    "news_unread",
    "pacman_failed",
    "bad_request",
    "not_found",
    "unavailable",
    UNREACHABLE,
    "vaur_mismatch",
    "unknown",
    "canceled",
    "failed",
];

pub(super) struct Backend {
    helper: Helper,
    following: JoinHandle<String>,
    accepted_from_the_window: UnboundedSender<String>,
    catalog_shown: bool,
}

struct Following {
    hub: Hub,
    follow: Call,
    naming: FirmwareNaming,
    accepted_from_the_window: UnboundedReceiver<String>,
}

impl Backend {
    pub(super) fn started(
        ctx: &Ctx,
        open_families: &BTreeMap<String, Value>,
    ) -> Result<Backend, HelperError> {
        let program = program(ctx)?;
        let helper = Helper::spawn_program(&program, &[SERVE])?;
        let follow = helper.call(FOLLOW, json!({}))?;
        log::info!("store backend started: {}", program.display());
        ctx.state(STATE, json!({ "backend": "starting" }));
        let (accepted_from_the_window, accepted) = mpsc::unbounded_channel();
        let following = Following {
            hub: ctx.hub.clone(),
            follow,
            naming: FirmwareNaming::new(helper.pidfd()),
            accepted_from_the_window: accepted,
        };
        let following = ctx.spawn(following.applied_until_gone());
        let backend = Backend {
            helper,
            following,
            accepted_from_the_window,
            catalog_shown: false,
        };
        for (topic, args) in open_families {
            backend.open(ctx, topic, args);
        }
        Ok(backend)
    }

    pub(super) async fn ended(&mut self) -> String {
        match (&mut self.following).await {
            Ok(why) => why,
            Err(error) => format!("following the backend: {error}"),
        }
    }

    pub(super) fn close(self) {
        self.following.abort();
        self.helper.close_input();
    }

    pub(super) fn show_catalog(&mut self, ctx: &Ctx) {
        if self.catalog_shown {
            return;
        }
        self.catalog_shown = true;
        self.sent(ctx, CATALOG, json!({}));
        self.sent(ctx, WATCH_FIRMWARE, json!({}));
        self.sent(ctx, WATCH_AUR, json!({}));
    }

    pub(super) fn network(&self, ctx: &Ctx, online: bool) {
        self.sent(ctx, NETWORK, json!({ "online": online }));
    }

    pub(super) fn open(&self, ctx: &Ctx, topic: &str, args: &Value) {
        self.sent(ctx, "open", json!({ "topic": topic, "args": args }));
    }

    pub(super) fn close_family(&self, ctx: &Ctx, topic: &str) {
        self.sent(ctx, "close", json!({ "topic": topic }));
    }

    pub(super) fn cancel_search(&self, ctx: &Ctx) {
        self.sent(ctx, "query", json!({ "gen": 0, "text": "" }));
    }

    pub(super) fn ask(&self, ctx: &Ctx, op: &str, cmd: Cmd) {
        let Cmd { args, reply, .. } = cmd;
        let call = match self.helper.call(op, args) {
            Ok(call) => call,
            Err(error) => return reply.err(refusal(&error)),
        };
        ctx.spawn(async move {
            reply.send(call.answer().await.map_err(|error| refusal(&error)));
        });
    }

    pub(super) fn run_from_the_window(&self, ctx: &Ctx, cmd: Cmd) {
        let Cmd { args, reply, .. } = cmd;
        let is_firmware = args.get("kind").and_then(Value::as_str) == Some(FIRMWARE);
        let call = match self.helper.call(RUN, args) {
            Ok(call) => call,
            Err(error) => return reply.err(refusal(&error)),
        };
        let accepted = self.accepted_from_the_window.clone();
        ctx.spawn(async move {
            let answer = call.answer().await.map_err(|error| refusal(&error));
            if is_firmware
                && let Ok(started) = &answer
                && let Some(job) = started.get("job").and_then(Value::as_str)
            {
                accepted.send(job.to_string()).ok();
            }
            reply.send(answer);
        });
    }

    fn sent(&self, ctx: &Ctx, op: &'static str, args: Value) {
        let call = match self.helper.call(op, args) {
            Ok(call) => call,
            Err(error) => {
                log::info!("store backend {op}: {error}");
                return;
            }
        };
        ctx.spawn(async move {
            if let Err(error) = call.answer().await {
                log::info!("store backend {op}: {error}");
            }
        });
    }
}

pub(super) fn mark_failed(ctx: &Ctx, why: &str) {
    log::warn!("store backend: {why}");
    ctx.state(STATE, json!({ "backend": "failed" }));
}

fn program(ctx: &Ctx) -> Result<PathBuf, HelperError> {
    let stand_in = env::var_os(STAND_IN_PROGRAM).map(PathBuf::from);
    match (ctx.opts.profile, stand_in) {
        (Profile::Live, _) | (Profile::Dev, None) => Ok(mars_prefix::bin().join(PROGRAM)),
        (Profile::Dev | Profile::Test, Some(stand_in)) => Ok(stand_in),
        (Profile::Test, None) => Err(HelperError::Spawn(io::Error::new(
            ErrorKind::NotFound,
            format!("a test core runs only {STAND_IN_PROGRAM}, never the installed {PROGRAM}"),
        ))),
    }
}

impl Following {
    async fn applied_until_gone(mut self) -> String {
        loop {
            tokio::select! {
                reply = self.follow.next() => match reply {
                    Reply::Note(note) => self.applied(note),
                    Reply::Done(_) => return "the backend ended its follow".to_string(),
                    Reply::Failed(failure) => return format!("follow failed: {}", failure.msg),
                    Reply::Gone => return "the backend stopped".to_string(),
                },
                Some(job) = self.accepted_from_the_window.recv() => {
                    self.naming.job_accepted(job, self.hub.get(JOB).as_ref());
                }
            }
        }
    }

    fn applied(&mut self, note: Value) {
        let is_job = note.get("topic").and_then(Value::as_str) == Some(JOB);
        apply(&self.hub, note);
        if is_job {
            self.naming.job_changed(self.hub.get(JOB).as_ref());
        }
    }
}

fn is_backend_topic(topic: &str) -> bool {
    (topic == STATE || topic.starts_with("store."))
        && ![EVENTS, PAGE, firmware_waiting::TOPIC].contains(&topic)
}

fn apply(hub: &Hub, mut note: Value) {
    let Some(topic) = note
        .get("topic")
        .and_then(Value::as_str)
        .filter(|topic| is_backend_topic(topic))
        .map(str::to_string)
    else {
        log::debug!("store backend: a note for no topic of its own");
        return;
    };
    if let Some(value) = note.get_mut("snap") {
        return hub.set_state(&topic, value.take());
    }
    if let Some(change) = note.get("set") {
        return hub.merge_state(&topic, change);
    }
    if let Some(Value::Array(rows)) = note.get_mut("list").map(Value::take) {
        return hub.set_list(&topic, rows);
    }
    log::debug!("store backend: a note for {topic} with no value");
}

fn refusal(error: &HelperError) -> CmdError {
    match error {
        HelperError::Failed(failure) => {
            let code = KNOWN_CODES
                .into_iter()
                .find(|known| *known == failure.code)
                .unwrap_or("failed");
            CmdError::new(code, failure.msg.clone())
        }
        HelperError::Gone => CmdError::unavailable("the Store's backend stopped".to_string()),
        other => CmdError::new("failed", other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backend_sets_only_the_store_topics_that_are_not_cores_own() {
        assert!(is_backend_topic(STATE));
        assert!(is_backend_topic("store.installed.firmware"));
        for core_own in [EVENTS, PAGE, firmware_waiting::TOPIC, "settings"] {
            assert!(!is_backend_topic(core_own), "{core_own}");
        }
    }
}
