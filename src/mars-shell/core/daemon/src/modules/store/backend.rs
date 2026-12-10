use std::collections::BTreeMap;
use std::env;
use std::io;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::options::Profile;
use crate::util::helper::{Call, Helper, HelperError, Reply};

use super::{BADGE, EVENTS, PAGE, STATE};

const PROGRAM: &str = "mars-store";
const STAND_IN_PROGRAM: &str = "MARS_STORE_PROGRAM";
const SERVE: &str = "serve";
const FOLLOW: &str = "follow";
const CATALOG: &str = "catalog";
const KNOWN_CODES: [&str; 13] = [
    "auth_refused",
    "download_failed",
    "build_failed",
    "no_space",
    "conflict",
    "news_unread",
    "pacman_failed",
    "bad_request",
    "not_found",
    "unavailable",
    "unknown",
    "canceled",
    "failed",
];

pub(super) struct Backend {
    helper: Helper,
    following: JoinHandle<String>,
    catalog_shown: bool,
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
        let following = ctx.spawn(applied_until_gone(ctx.hub.clone(), follow));
        let backend = Backend {
            helper,
            following,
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
    }

    pub(super) fn open(&self, ctx: &Ctx, topic: &str, args: &Value) {
        self.sent(ctx, "open", json!({ "topic": topic, "args": args }));
    }

    pub(super) fn close_family(&self, ctx: &Ctx, topic: &str) {
        self.sent(ctx, "close", json!({ "topic": topic }));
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

async fn applied_until_gone(hub: Hub, mut follow: Call) -> String {
    loop {
        match follow.next().await {
            Reply::Note(note) => apply(&hub, note),
            Reply::Done(_) => return "the backend ended its follow".to_string(),
            Reply::Failed(failure) => return format!("follow failed: {}", failure.msg),
            Reply::Gone => return "the backend stopped".to_string(),
        }
    }
}

fn is_backend_topic(topic: &str) -> bool {
    (topic == STATE || topic.starts_with("store.")) && ![EVENTS, BADGE, PAGE].contains(&topic)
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
