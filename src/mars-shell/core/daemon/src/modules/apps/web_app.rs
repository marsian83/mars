use std::io;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::util::desktop::{self, Entry};
use crate::util::xdg;

const IN_ITS_ID: &str = ".webapp-";
const STARTS_ONE: &str = "-taskbar-tab";

#[must_use]
pub(super) fn is_web_app(entry: &Entry) -> bool {
    entry.id.contains(IN_ITS_ID) && entry.exec.contains(STARTS_ONE) && entry.data_dir == xdg::data()
}

pub(super) async fn remove(ctx: &Ctx, cmd: Cmd) {
    let removed = removed(ctx, &cmd.args).await;
    cmd.reply.send(removed.map(|()| json!({})));
}

async fn removed(ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
    ctx.acting()?;
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request("id: a web app from apps.installed".into()))?;
    let launcher =
        launcher_of(id).ok_or_else(|| CmdError::not_found(format!("no web app {id}")))?;
    match tokio::fs::remove_file(&launcher).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(CmdError::new("failed", error.to_string()))
        }
        _ => Ok(()),
    }
}

fn launcher_of(id: &str) -> Option<PathBuf> {
    desktop::installed_apps()
        .entries()
        .iter()
        .find(|entry| entry.id == id && is_web_app(entry))
        .map(|entry| entry.file.clone())
}
