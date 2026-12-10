mod pam;

use std::env;
use std::path::PathBuf;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedSender;

use self::pam::Verdict;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::util::accounts::Accounts;

const SERVICE: &str = "mars-lock";
const CONFIG_DIR: &str = "MARS_PAM_DIR";
const CHECK_LIMIT: Duration = Duration::from_mins(1);
const REFUSED: &str = "Authentication failed";

pub struct Lock;

impl Module for Lock {
    fn id(&self) -> &'static str {
        "lock"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("lock".into(), Kind::State)]
    }

    fn timeout(&self, _verb: &str) -> Option<Duration> {
        Some(CHECK_LIMIT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { run(ctx).await })
    }
}

struct LockState {
    checking: bool,
}

impl LockState {
    fn to_json(&self) -> Value {
        json!({ "ready": true, "checking": self.checking })
    }
}

fn user_name() -> Option<String> {
    if let Ok(name) = env::var("USER")
        && !name.is_empty()
    {
        return Some(name);
    }
    Accounts::read()
        .user_name(rustix::process::getuid().as_raw())
        .map(str::to_string)
}

fn refusal(notes: &[String]) -> CmdError {
    let said = notes.join(" ");
    CmdError::new(
        "refused",
        if said.trim().is_empty() {
            REFUSED.to_string()
        } else {
            said
        },
    )
}

fn secret_of(cmd: &Cmd) -> Result<String, CmdError> {
    match cmd.args.get("secret").and_then(Value::as_str) {
        Some(secret) if !secret.is_empty() => Ok(secret.to_string()),
        _ => Err(CmdError::bad_request(
            "lock.check needs a non-empty secret".into(),
        )),
    }
}

fn check(ctx: &Ctx, cmd: Cmd, state: &mut LockState, finished: &UnboundedSender<()>) {
    if cmd.verb != "lock.check" {
        cmd.reply
            .err(CmdError::unknown(format!("no command {}", cmd.verb)));
        return;
    }
    if let Err(error) = ctx.acting() {
        cmd.reply.err(error);
        return;
    }
    if state.checking {
        cmd.reply.err(CmdError::new(
            "busy",
            "a password is already being checked".into(),
        ));
        return;
    }
    let secret = match secret_of(&cmd) {
        Ok(secret) => secret,
        Err(error) => {
            cmd.reply.err(error);
            return;
        }
    };
    let Some(user) = user_name() else {
        cmd.reply
            .err(CmdError::unavailable("no user name for this uid".into()));
        return;
    };
    state.checking = true;
    let config_dir = env::var_os(CONFIG_DIR).map(PathBuf::from);
    let finished = finished.clone();
    ctx.spawn(async move {
        let checked = tokio::task::spawn_blocking(move || {
            pam::authenticate(SERVICE, &user, &secret, config_dir.as_deref())
        })
        .await;
        let answer = match checked {
            Ok(Ok(Verdict::Accepted)) => Ok(json!({})),
            Ok(Ok(Verdict::Refused { notes })) => Err(refusal(&notes)),
            Ok(Err(error)) => Err(CmdError::unavailable(error.to_string())),
            Err(error) => Err(CmdError::unavailable(format!("the check stopped: {error}"))),
        };
        cmd.reply.send(answer);
        crate::util::send_if_listening(&finished, ());
    });
}

async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let (finished_tx, mut finished) = mpsc::unbounded_channel();
    let mut state = LockState { checking: false };
    ctx.state("lock", state.to_json());
    loop {
        tokio::select! {
            Some(()) = finished.recv() => state.checking = false,
            cmd = ctx.cmd() => check(&ctx, cmd, &mut state, &finished_tx),
        }
        ctx.state("lock", state.to_json());
    }
}
