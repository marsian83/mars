use std::time::Instant;

use serde_json::{Value, json};

use super::center::{Asking, Center, Out, Post};
use super::note;
use super::runner::Runner;
use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::util;
use crate::util::desktop;

type Answer = Result<Value, CmdError>;

fn id_arg(args: &Value) -> Result<u32, CmdError> {
    args.get("id")
        .and_then(|id| {
            id.as_u64()
                .or_else(|| id.as_str().and_then(|text| text.parse().ok()))
        })
        .and_then(|id| u32::try_from(id).ok())
        .ok_or_else(|| CmdError::bad_request("id: a notification's id".into()))
}

fn bool_arg(args: &Value, name: &str) -> Option<bool> {
    args.get(name).and_then(Value::as_bool)
}

fn action_pairs(args: &Value) -> Vec<(String, String)> {
    args.get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let key = pair.get(0)?.as_str()?;
            let label = pair.get(1)?.as_str()?;
            Some((key.to_string(), label.to_string()))
        })
        .collect()
}

fn nothing_to_say() -> Value {
    json!({})
}

impl Runner {
    pub(super) async fn command(&mut self, cmd: Cmd) {
        let args = &cmd.args;
        let answer = match cmd.verb.as_str() {
            "notify.front" => {
                self.front(args).await;
                return;
            }
            "notify.dismiss" => self.dismiss(args).await,
            "notify.dismiss_latest" => self.change(Center::dismiss_latest).await,
            "notify.dismiss_all" => self.change(Center::dismiss_all).await,
            "notify.clear" => self.change(|center| center.clear(None)).await,
            "notify.clear_group" => self.clear_group(args).await,
            "notify.dnd" => {
                let on = bool_arg(args, "on").unwrap_or(!self.center.dnd);
                let for_s = args.get("for_s").and_then(Value::as_u64).filter(|s| *s > 0);
                self.dnd_from = args::lenient_text(args, "from")
                    .unwrap_or_default()
                    .to_string();
                self.dnd_until = for_s.filter(|_| on).map(|s| util::now_whole_s() + s);
                self.change(|center| center.set_dnd(on)).await
            }
            "notify.hold" => {
                let hovered = bool_arg(args, "on").unwrap_or(false);
                self.center.set_hovered(hovered, Instant::now());
                Ok(nothing_to_say())
            }
            "notify.invoke" => self.invoke(args).await,
            "notify.reply" => self.reply(args).await,
            "notify.copy_code" => self.copy_code(args).await,
            "notify.post" => self.post(args, cmd.from.role.is_none()).await,
            "notify.withdraw" => self.withdraw(args).await,
            other => Err(CmdError::unknown(format!("no command {other}"))),
        };
        cmd.reply.send(answer);
    }

    async fn change(&mut self, change: impl FnOnce(&mut Center) -> Vec<Out>) -> Answer {
        let out = change(&mut self.center);
        self.apply(out).await;
        Ok(nothing_to_say())
    }

    async fn dismiss(&mut self, args: &Value) -> Answer {
        let id = id_arg(args)?;
        self.change(|center| center.dismiss(id)).await
    }

    async fn clear_group(&mut self, args: &Value) -> Answer {
        let group = args::lenient_text(args, "group")
            .ok_or_else(|| CmdError::bad_request("group: an app's group".into()))?
            .to_string();
        self.change(|center| center.clear(Some(&group))).await
    }

    async fn invoke(&mut self, args: &Value) -> Answer {
        let key = args::lenient_text(args, "key").unwrap_or("default");
        let token = args::lenient_text(args, "token");
        let id = id_arg(args)?;
        let out = self
            .center
            .invoke(id, key, token)
            .ok_or_else(|| CmdError::not_found(format!("no notification {id}")))?;
        self.apply(out).await;
        Ok(nothing_to_say())
    }

    async fn reply(&mut self, args: &Value) -> Answer {
        let id = id_arg(args)?;
        let text = args::lenient_text(args, "text")
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| CmdError::bad_request("text: the reply, not empty".into()))?;
        let out = self.center.reply(id, text).ok_or_else(|| {
            CmdError::not_found(format!("no notification {id} waiting for a reply"))
        })?;
        self.apply(out).await;
        Ok(nothing_to_say())
    }

    async fn copy_code(&mut self, args: &Value) -> Answer {
        self.ctx.acting()?;
        let id = id_arg(args)?;
        let out = self
            .center
            .copy_code(id)
            .ok_or_else(|| CmdError::not_found(format!("no code in notification {id}")))?;
        self.apply(out).await;
        Ok(nothing_to_say())
    }

    async fn post(&mut self, args: &Value, from_a_module: bool) -> Answer {
        let text = |name: &str| args::lenient_text(args, name).unwrap_or("");
        let actions = action_pairs(args);
        let post = Post {
            app: text("app"),
            summary: text("summary"),
            body: text("body"),
            icon: text("icon"),
            icon_wearer: note::icon_wearer(&desktop::installed_apps(), text("icon")),
            urgency: args
                .get("urgency")
                .and_then(Value::as_i64)
                .unwrap_or(note::NORMAL),
            key: args::lenient_text(args, "key"),
            transient: bool_arg(args, "transient").unwrap_or(false),
            silent: bool_arg(args, "suppress_sound").unwrap_or(false),
            actions: &actions,
            answer_to: args::lenient_text(args, "answer_to").filter(|_| from_a_module),
        };
        let note = self.center.post(&post, util::now_s());
        let id = note.id;
        self.notify(note, Asking::First, Instant::now()).await;
        Ok(json!({ "id": id }))
    }

    async fn withdraw(&mut self, args: &Value) -> Answer {
        let key = args::lenient_text(args, "key")
            .ok_or_else(|| CmdError::bad_request("key: the key it was posted with".into()))?
            .to_string();
        self.change(|center| center.withdraw(&key, Instant::now()))
            .await
    }

    async fn front(&mut self, args: &Value) {
        let words: Vec<&str> = args["words"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let out = match words.first().copied() {
            Some("dismiss-latest") => self.center.dismiss_latest(),
            Some("dismiss-all") => self.center.dismiss_all(),
            Some("dnd") => {
                let on = match words.get(1).copied().unwrap_or("toggle") {
                    "toggle" => !self.center.dnd,
                    word => word == "on",
                };
                self.dnd_from.clear();
                self.dnd_until = None;
                self.center.set_dnd(on)
            }
            Some("clear") => self.center.clear(None),
            _ => Vec::new(),
        };
        self.apply(out).await;
    }
}
