mod notice;
#[cfg(test)]
mod tests;

use std::env;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::state_file_watch::StateFileWatch;
use crate::util::xdg;
use notice::{NoticeKind, Undone};

const BOOT_STATE: &str = "/var/lib/mars-boot";
const BOOT_STATE_VAR: &str = "MARS_BOOT_STATE_DIR";
const NOTICE_FILE: &str = "undone-notice";
const HELD_FILE: &str = "held";
const APP: &str = "Software Update";
const ICON: &str = "system-software-update";
const ANSWERED: &str = "undone.note_answered";
const HISTORY_ANSWERED: &str = "undone.history_answered";
const OPEN_ACTION: &str = "default";
const STORE_PAGE: &str = "installed";
const SETTINGS_PAGE: &str = "about";
const HISTORY_ROW: &str = "Update History";

pub(super) struct UndoneNotice;

impl Module for UndoneNotice {
    fn id(&self) -> &'static str {
        "undone"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut watch = StateFileWatch::new(boot_state(), NOTICE_FILE)?;
            show_once(&ctx, &watch).await;
            loop {
                tokio::select! {
                    changed = watch.changed() => {
                        changed?;
                        show_once(&ctx, &watch).await;
                    }
                    cmd = ctx.cmd() => answer(&ctx, cmd),
                }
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

async fn show_once(ctx: &Ctx, watch: &StateFileWatch) {
    let Some(text) = read_text(&watch.path()).await else {
        return;
    };
    let Some(undone) = Undone::parse(&text) else {
        log::info!("undone: {} is not a notice", watch.path().display());
        return;
    };
    let seen = read_text(&seen_path()).await;
    if !undone.is_new(seen.as_deref()) {
        return;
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
        return;
    }
    let (open_label, answer_to) = open_action(undone.kind);
    let posted = ctx.hub.tell(
        "notify",
        "notify.post",
        json!({"app": APP, "summary": summary, "body": body, "icon": ICON,
               "key": format!("undone:{}", undone.kept),
               "actions": [[OPEN_ACTION, open_label]], "answer_to": answer_to}),
    );
    if !posted {
        log::info!("undone: no notifications here to tell {}", undone.kept);
        return;
    }
    if let Err(error) = write_atomically(&seen_path(), undone.kept.as_bytes(), Link::Replace) {
        log::warn!("undone: remembering {}: {error}", undone.kept);
    }
}
