use serde_json::json;

use super::TOPIC;
use super::commands::{Changes, changed, level_change, size_changes, websites_change};
use super::shown::state_now;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::theme::trial::SettingsFiles;

pub(super) async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let files = SettingsFiles::of(&ctx.opts.dir);
    let state = tokio::task::spawn_blocking({
        let files = files.clone();
        move || state_now(&files)
    })
    .await?;
    ctx.state(TOPIC, state);
    loop {
        let cmd = ctx.cmd().await;
        let changes: Changes = match cmd.verb.as_str() {
            "corners.set" => size_changes,
            "corners.level" => level_change,
            "corners.websites" => websites_change,
            verb => {
                cmd.reply
                    .err(CmdError::unknown(format!("no command {verb}")));
                continue;
            }
        };
        let written = changed(&ctx, &files, &cmd.args, changes).await;
        cmd.reply.send(written.map(|()| json!({})));
    }
}
