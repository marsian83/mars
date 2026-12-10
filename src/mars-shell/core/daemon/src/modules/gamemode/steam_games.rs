use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;
use tokio::task;
use tokio::task::JoinError;
use tokio::task::JoinSet;
use tokio::time;

use super::launch_option_files;
use super::launch_option_files::Counted;
use super::launch_options::Wrapper;
use super::processes;
use super::processes::SteamProcesses;
use super::steam_play;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::mailbox::Reply;
use crate::module::Ctx;
use crate::modules::spawn;
use crate::util::child_env::child_env;
use crate::util::steam::installed;
use crate::util::system_root;

pub(super) const REWRITE_TIMEOUT: Duration = Duration::from_mins(1);
const STEAM_CLOSES_WITHIN: Duration = Duration::from_secs(30);
const STEAM_EXIT_POLL: Duration = Duration::from_millis(250);
const STEAM: &str = "steam";

pub(super) struct Rewritten {
    reply: Reply,
    answer: Result<Value, CmdError>,
}

impl Rewritten {
    pub(super) fn send(self) {
        self.reply.send(self.answer);
    }
}

pub(super) struct SteamGames {
    root: PathBuf,
    counted: Option<Counted>,
    rewriting: JoinSet<Rewritten>,
}

fn internal(error: &JoinError) -> CmdError {
    CmdError::new("internal", error.to_string())
}

impl SteamGames {
    pub(super) async fn counted() -> Result<SteamGames, JoinError> {
        let mut games = SteamGames {
            root: installed::root(),
            counted: None,
            rewriting: JoinSet::new(),
        };
        games.recount().await?;
        Ok(games)
    }

    pub(super) async fn recount(&mut self) -> Result<(), JoinError> {
        let root = self.root.clone();
        self.counted = task::spawn_blocking(move || {
            let ge_proton = steam_play::ge_proton(&system_root());
            launch_option_files::counted(&root, ge_proton.as_deref())
        })
        .await?;
        Ok(())
    }

    #[must_use]
    pub(super) fn state(&self) -> Value {
        self.counted.map_or(Value::Null, |counted| {
            json!({
                "games": counted.games,
                "with_mars_game": counted.with_mars_game,
                "ge_by_default": counted.ge_by_default,
                "busy": !self.rewriting.is_empty(),
            })
        })
    }

    pub(super) fn start_rewriting(&mut self, ctx: &Ctx, cmd: Cmd) {
        let wrapper = match self.asked(ctx, &cmd) {
            Ok(wrapper) => wrapper,
            Err(error) => return cmd.reply.err(error),
        };
        let root = self.root.clone();
        self.rewriting.spawn(async move {
            Rewritten {
                answer: rewritten(root, wrapper).await,
                reply: cmd.reply,
            }
        });
    }

    fn asked(&self, ctx: &Ctx, cmd: &Cmd) -> Result<Wrapper, CmdError> {
        ctx.acting()?;
        let Some(Value::Bool(on)) = cmd.args.get("on") else {
            return Err(CmdError::bad_request("on: true or false".into()));
        };
        if self.counted.is_none() {
            return Err(CmdError::unavailable("Steam isn't installed".into()));
        }
        if !self.rewriting.is_empty() {
            return Err(CmdError::new(
                "busy",
                "The launch options are being changed".into(),
            ));
        }
        Ok(Wrapper::wanted(*on))
    }

    pub(super) async fn rewriting_ended(&mut self) -> Option<Result<Rewritten, JoinError>> {
        self.rewriting.join_next().await
    }
}

async fn steam_processes(proc: PathBuf) -> Result<SteamProcesses, CmdError> {
    task::spawn_blocking(move || processes::running(&proc))
        .await
        .map_err(|error| internal(&error))
}

async fn rewritten(root: PathBuf, wrapper: Wrapper) -> Result<Value, CmdError> {
    let proc = processes::proc_folder();
    let running = steam_processes(proc.clone()).await?;
    if running.a_game {
        return Err(CmdError::new("playing", "Close the game first".into()));
    }
    if running.steam {
        shut_down_steam(&proc).await?;
    }
    let edited = task::spawn_blocking(move || {
        let ge_proton = steam_play::ge_proton(&system_root());
        launch_option_files::rewrite(&root, wrapper, ge_proton.as_deref())
    })
    .await
    .map_err(|error| internal(&error))
    .flatten();
    let restarted = if running.steam {
        start_steam_again().await
    } else {
        Ok(())
    };
    let edited = edited?;
    restarted?;
    Ok(json!({"games": edited.games, "changed": edited.changed}))
}

async fn shut_down_steam(proc: &Path) -> Result<(), CmdError> {
    let mut command = Command::new(STEAM);
    command
        .arg("-shutdown")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child_env(&mut command, None);
    let mut shutdown = tokio::process::Command::from(command);
    shutdown.kill_on_drop(true);
    let closed = time::timeout(STEAM_CLOSES_WITHIN, async {
        shutdown
            .status()
            .await
            .map_err(|error| CmdError::new("failed", format!("{STEAM} -shutdown: {error}")))?;
        while steam_processes(proc.to_path_buf()).await?.steam {
            time::sleep(STEAM_EXIT_POLL).await;
        }
        Ok(())
    })
    .await;
    closed.unwrap_or_else(|_| {
        Err(CmdError::new(
            "steam_busy",
            format!(
                "Steam didn't close within {} s",
                STEAM_CLOSES_WITHIN.as_secs()
            ),
        ))
    })
}

async fn start_steam_again() -> Result<(), CmdError> {
    spawn::start_in_background(&[STEAM, "-silent"], None)
        .await
        .map_err(|error| {
            CmdError::new("failed", format!("Steam didn't start again: {}", error.msg))
        })
}
