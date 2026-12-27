mod notice;
#[cfg(test)]
mod tests;

use std::env;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;
use tokio::task;
use tokio::time::Instant;

use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::util;
use crate::util::atomic_file;
use crate::util::atomic_file::Link;
use crate::util::state_file_watch::StateFileWatch;
use crate::util::xdg;
use notice::NoticeKind;
use notice::Undone;

const BOOT_STATE: &str = "/var/lib/mars-boot";
const BOOT_STATE_VAR: &str = "MARS_BOOT_STATE_DIR";
const NOTICE_FILE: &str = "undone-notice";
const HELD_FILE: &str = "held";
const APP: &str = "Software Update";
const ICON: &str = "com.marslinux.store";
const ANSWERED: &str = "undone.note_answered";
const HISTORY_ANSWERED: &str = "undone.history_answered";
const OPEN_ACTION: &str = "default";
const STORE_PAGE: &str = "installed";
const SETTINGS_PAGE: &str = "about";
const HISTORY_ROW: &str = "Update History";
const RETRY_AFTER: Duration = Duration::from_secs(5);

pub struct UndoneNotice;

impl Module for UndoneNotice {
    fn id(&self) -> &'static str {
        "undone"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut watch = StateFileWatch::new(boot_state(), NOTICE_FILE)?;
            let seen = seen_path();
            let mut retry = show_once(&ctx, &watch, &seen).await;
            loop {
                tokio::select! {
                    changed = watch.changed() => changed?,
                    () = util::sleep_until(retry) => {}
                    cmd = ctx.cmd() => {
                        answer(&ctx, cmd);
                        continue;
                    }
                }
                retry = show_once(&ctx, &watch, &seen).await;
            }
        })
    }
}

fn answer(ctx: &Ctx, cmd: Cmd) {
    match cmd.verb.as_str() {
        ANSWERED => {
            ctx.hub
                .tell("store", "store.open", json!({"page": STORE_PAGE}));
        }
        HISTORY_ANSWERED => {
            ctx.hub.tell(
                "settings",
                "settings.open",
                json!({"page": SETTINGS_PAGE, "row": HISTORY_ROW}),
            );
        }
        verb => {
            let error = CmdError::unknown(format!("no command {verb}"));
            return cmd.reply.err(error);
        }
    }
    cmd.reply.send(Ok(json!({})));
}

fn open_action(kind: NoticeKind) -> (&'static str, &'static str) {
    match kind {
        NoticeKind::Rescued => ("Open Store", ANSWERED),
        NoticeKind::Undid | NoticeKind::NotUndone => ("Open Update History", HISTORY_ANSWERED),
    }
}

fn boot_state() -> PathBuf {
    env::var_os(BOOT_STATE_VAR).map_or_else(|| PathBuf::from(BOOT_STATE), PathBuf::from)
}

fn seen_path() -> PathBuf {
    xdg::state().join("mars/undone-seen")
}

async fn read_text(path: &Path) -> Option<String> {
    match tokio::fs::read_to_string(path).await {
        Ok(text) => Some(text),
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::info!("undone: {}: {error}", path.display());
            }
            None
        }
    }
}

async fn show_once(ctx: &Ctx, watch: &StateFileWatch, seen_file: &Path) -> Option<Instant> {
    let text = read_text(&watch.path()).await?;
    let Some(undone) = Undone::parse(&text) else {
        log::info!("undone: {} is not a notice", watch.path().display());
        return None;
    };
    let seen = read_text(seen_file).await;
    if !undone.is_new(seen.as_deref()) {
        return None;
    }
    let waiting = match undone.waiting() {
        Some(waiting) => waiting,
        None if undone.holds_packages() => {
            let held = read_text(&watch.path().with_file_name(HELD_FILE)).await;
            notice::held_count(held.as_deref().unwrap_or(""))
        }
        None => 0,
    };
    let (summary, body) = undone.words(waiting);
    if ctx.acting().is_err() {
        log::info!("undone (observing): would notify {summary}: {body}");
        return None;
    }
    ctx.hub.mailbox("notify")?;
    let (open_label, answer_to) = open_action(undone.kind);
    let posted = ctx.hub.ask(
        "notify.post",
        json!({"app": APP, "summary": summary, "body": body, "icon": ICON,
               "key": format!("undone:{}", undone.kept),
               "actions": [[OPEN_ACTION, open_label]], "answer_to": answer_to}),
    );
    match posted.await {
        Ok(Ok(_)) => remember(seen_file, undone.kept).await,
        Ok(Err(error)) => {
            log::info!("undone: posting {}: {}", undone.kept, error.msg);
            return Some(Instant::now() + RETRY_AFTER);
        }
        Err(_) => {
            log::info!("undone: no answer for {}", undone.kept);
            return Some(Instant::now() + RETRY_AFTER);
        }
    }
    None
}

async fn remember(path: &Path, kept: String) {
    let file = path.to_owned();
    let result = task::spawn_blocking(move || {
        atomic_file::write_atomically(&file, kept.as_bytes(), Link::Replace)
    })
    .await;
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::warn!("undone: writing {}: {error}", path.display()),
        Err(error) => log::warn!("undone: remembering the notice: {error}"),
    }
}
