use std::path::PathBuf;

use mars_core_proto::Role;
use serde_json::{Value, json};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::saved_prefs::SavedPrefs;
use crate::util::xdg;

const PANE_PREFIX: &str = "panes.";

fn panes_file() -> PathBuf {
    xdg::state().join("mars/panes.json")
}

pub struct Core;

impl Module for Core {
    fn id(&self) -> &'static str {
        "core"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut panes = SavedPrefs::load(&ctx.hub, PANE_PREFIX, panes_file()).await;
            loop {
                tokio::select! {
                    () = panes.changed() => panes.save_if_changed(&ctx.hub).await,
                    cmd = ctx.cmd() => handle(&ctx, cmd),
                }
            }
        })
    }
}

fn handle(ctx: &Ctx, cmd: Cmd) {
    let role = cmd.from.role;
    match cmd.verb.as_str() {
        "core.ping" => cmd.reply.ok(json!({})),
        "ui.shown" => {
            if !matches!(role, Some(Role::Ui | Role::Locker)) {
                return cmd.reply.err(CmdError::denied(
                    "only the ui or the locker says what is shown".into(),
                ));
            }
            let Some(list) = cmd.args.get("surfaces").and_then(Value::as_array) else {
                return cmd
                    .reply
                    .err(CmdError::bad_request("surfaces: a list of names".into()));
            };
            let surfaces: Vec<String> = list
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect();
            ctx.hub.set_shown(cmd.from.client, surfaces);
            cmd.reply.ok(json!({}));
        }
        "ui.pref.set" => {
            let Some(key) = cmd.args.get("key").and_then(Value::as_str) else {
                return cmd.reply.err(CmdError::bad_request("key: a string".into()));
            };
            let value = cmd.args.get("value").cloned().unwrap_or(Value::Null);
            ctx.hub.merge_state("ui.prefs", &json!({ key: value }));
            cmd.reply.ok(json!({}));
        }
        "prompt.answer" | "prompt.cancel" | "prompt.password" => {
            if role != Some(Role::Ui) {
                return cmd
                    .reply
                    .err(CmdError::denied("only the ui answers prompts".into()));
            }
            let Some(id) = cmd.args.get("id").and_then(Value::as_str) else {
                return cmd
                    .reply
                    .err(CmdError::bad_request("id: the prompt's id".into()));
            };
            if let Some(owner) = ctx.hub.prompt_owner(id) {
                ctx.hub.forward(&owner, cmd);
            } else {
                cmd.reply
                    .err(CmdError::not_found(format!("no prompt {id}")));
            }
        }
        verb => {
            cmd.reply.err(
                CmdError::unknown(format!("no command {verb}")).with_detail(json!({"do": verb})),
            );
        }
    }
}
