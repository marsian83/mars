mod activation_launch;
mod app_identity;
mod app_scopes;
mod board;
mod bringing_back;
mod cancelling;
mod commands;
mod icon_file;
mod pending_launch;
mod skeleton;
mod theme_cache;

use std::io;

use mars_core_proto::Kind;
use serde_json::Value;
use tokio::task;
use tokio::time::Instant;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::hypr;
use crate::util;
use crate::util::desktop;
use app_identity::AppIdentity;
use board::Board;
use bringing_back::bring_back;
use commands::{
    Asked, BRING_BACK, BringBack, Cancelled, CardShown, Claimed, Exited, Failed, SlotReleased,
    WindowOpened,
};
use commands::{
    CANCELLED, CARD_SHOWN, CLAIMED, EXITED, FAILED, MODULE, SLOT_RELEASED, STARTED, Started,
    WINDOW_OPENED, arguments,
};
use icon_file::IconFolders;
use pending_launch::{AppWas, PendingLaunch};
use skeleton::Eval;

pub use activation_launch::ActivationLaunch;
pub use bringing_back::bring_back_minimized;
pub use commands::{Placement, WindowEvent};
pub use skeleton::lua_string;

const TOPIC: &str = "launch";

pub struct Launch;

impl Module for Launch {
    fn id(&self) -> &'static str {
        MODULE
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::List)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut board = Board::default();
            let eval = Eval::Hyprland;
            if ctx.acting().is_ok() {
                ctx.spawn(app_scopes::follow(ctx.hub.clone()));
            }
            ctx.list(TOPIC, board.rows());
            loop {
                tokio::select! {
                    cmd = ctx.cmd() => answer(&ctx, &mut board, &eval, cmd).await,
                    () = util::sleep_until(board.next_deadline()) => {
                        eval.apply(board.advance(Instant::now())).await;
                    }
                }
                ctx.list(TOPIC, board.rows());
            }
        })
    }
}

async fn answer(ctx: &Ctx, board: &mut Board, eval: &Eval, cmd: Cmd) {
    let Cmd {
        verb,
        args,
        from,
        reply,
    } = cmd;
    let internal = from.role.is_none();
    let done = match verb.as_str() {
        STARTED if internal => match ctx.acting() {
            Ok(()) => started(board, eval, args).await,
            Err(observing) => Err(observing),
        },
        EXITED if internal => exited(board, eval, args).await,
        FAILED if internal => failed(board, eval, args).await,
        WINDOW_OPENED if internal => window_opened(board, eval, args).await,
        CLAIMED if internal => {
            arguments::<Claimed>(args).map(|claimed| board.claimed(&claimed.token))
        }
        SLOT_RELEASED if internal => {
            arguments::<SlotReleased>(args).map(|released| board.slot_released(&released.token))
        }
        CARD_SHOWN if internal => {
            arguments::<CardShown>(args).map(|shown| board.card_shown(&shown.token))
        }
        BRING_BACK if internal => match arguments::<BringBack>(args) {
            Ok(asked) => bring_back(board, eval, &asked.desktop_id).await,
            Err(error) => Err(error),
        },
        CANCELLED if internal => cancelled(board, eval, args).await,
        _ => Err(CmdError::unknown(format!("no command {verb}"))),
    };
    reply.send(done.map(|()| Value::Object(serde_json::Map::new())));
}

async fn started(board: &mut Board, eval: &Eval, args: Value) -> Result<(), CmdError> {
    let started: Started = arguments(args)?;
    let desktop_id = started.desktop_id.clone();
    let (identity, clients) = tokio::join!(
        task::spawn_blocking(move || identity_of(&desktop_id)),
        open_classes()
    );
    let identity = identity.map_err(|error| CmdError::new("internal", error.to_string()))?;
    let (Some(identity), Ok(open_classes)) = (identity, clients) else {
        return Ok(());
    };
    let launch = PendingLaunch::new(started, identity, &open_classes, Instant::now());
    admit(board, eval, launch).await;
    Ok(())
}

async fn admit(board: &mut Board, eval: &Eval, mut launch: PendingLaunch) {
    match (launch.asked, launch.app_was) {
        (Asked::AnyWindow, AppWas::Open) => return,
        (Asked::AnyWindow, AppWas::Closed) => {
            if let Some(waiting) = board.waiting_launch_of(launch.desktop_id()) {
                waiting.handed_on_to(launch);
                return;
            }
        }
        (Asked::NewWindow, _) => {}
    }
    launch.reserved = eval.reserve(&launch).await;
    board.add(launch);
}

async fn window_opened(board: &mut Board, eval: &Eval, args: Value) -> Result<(), CmdError> {
    let opened: WindowOpened = arguments(args)?;
    eval.apply(board.window_opened(&opened.class)).await;
    Ok(())
}

async fn cancelled(board: &mut Board, eval: &Eval, args: Value) -> Result<(), CmdError> {
    let cancelled: Cancelled = arguments(args)?;
    let Some(launch) = board.take(&cancelled.token) else {
        return Ok(());
    };
    eval.apply(board::release_of(&launch).into_iter().collect())
        .await;
    if let Some(unit) = &launch.unit {
        cancelling::stop_unless_it_has_a_window(unit).await;
    }
    Ok(())
}

async fn failed(board: &mut Board, eval: &Eval, args: Value) -> Result<(), CmdError> {
    let failed: Failed = arguments(args)?;
    if let Some(launch) = board.take(&failed.token) {
        eval.apply(board::release_of(&launch).into_iter().collect())
            .await;
    }
    Ok(())
}

async fn exited(board: &mut Board, eval: &Eval, args: Value) -> Result<(), CmdError> {
    let exited: Exited = arguments(args)?;
    let open_classes = open_classes().await.unwrap_or_default();
    eval.apply(board.process_exited(&exited.token, Instant::now(), &open_classes))
        .await;
    Ok(())
}

fn identity_of(desktop_id: &str) -> Option<AppIdentity> {
    let apps = desktop::installed_apps();
    let entry = apps.entry(desktop_id)?;
    Some(AppIdentity::of(entry, &IconFolders::of_user()))
}

async fn open_classes() -> io::Result<Vec<String>> {
    Ok(classes_of(&hypr::socket::query("clients").await?))
}

fn classes_of(clients: &Value) -> Vec<String> {
    clients
        .as_array()
        .into_iter()
        .flatten()
        .filter(|client| {
            client
                .get("mapped")
                .and_then(Value::as_bool)
                .unwrap_or(true)
        })
        .flat_map(|client| ["class", "initialClass"].map(|key| client.get(key)))
        .filter_map(|class| Some(class?.as_str()?.to_lowercase()))
        .filter(|class| !class.is_empty())
        .collect()
}

#[cfg(test)]
mod tests;
