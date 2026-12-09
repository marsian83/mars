use serde_json::json;

use super::acting;
use crate::hub::Hub;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::modules::spawn;

pub(super) fn joining(hub: Hub, link: String, token: Option<String>, cmd: Cmd) {
    tokio::spawn(async move {
        let opened = spawn::open_as_app(&hub, &link, token).await;
        cmd.reply.send(opened.map(|()| json!({})));
    });
}

pub(super) fn adding(url: String, cmd: Cmd) {
    tokio::task::spawn_blocking(move || {
        let answer = acting::add(&url)
            .map(|()| json!({}))
            .map_err(|refused| CmdError::new("failed", refused.to_string()));
        cmd.reply.send(answer);
    });
}

pub(super) fn removing(id: String, cmd: Cmd) {
    tokio::task::spawn_blocking(move || {
        let answer = match acting::remove(&id) {
            Ok(true) => Ok(json!({})),
            Ok(false) => Err(CmdError::not_found(format!("no calendar {id}"))),
            Err(error) => Err(CmdError::new("failed", format!("removing it: {error}"))),
        };
        cmd.reply.send(answer);
    });
}

pub(super) fn refreshing(cmd: Cmd) {
    tokio::task::spawn_blocking(move || {
        let answer = acting::refresh()
            .map(|()| json!({}))
            .map_err(|refused| CmdError::new("failed", refused.to_string()));
        cmd.reply.send(answer);
    });
}
