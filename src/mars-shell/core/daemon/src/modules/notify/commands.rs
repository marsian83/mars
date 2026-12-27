use std::time::Instant;

use serde_json::{Value, json};

use super::center::{Asking, Center, Out, Post};
use super::choices::seconds_asked;
use super::length::Length;
use super::night::next_morning;
use super::note;
use super::origin::{Origin, Said};
use super::runner::Runner;
use super::saved;
use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::util;
use crate::util::desktop;

type Answer = Result<Value, CmdError>;

const UNTIL_MORNING: &str = "morning";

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
        self.a_choice_changed = false;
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
            "notify.dnd" => self.dnd(args).await,
            "notify.app" => self.choose_for_app(args).await,
            "notify.choose" => self.choose_quiet_times(args).await,
            "notify.lift" => self.turn_off_for_now().await,
            "notify.count" if cmd.from.role.is_none() => self.count_from(args),
            "notify.count" => Err(CmdError::denied("notify.count is core's own".into())),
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
        match answer {
            Ok(answer) if self.a_choice_changed => {
                self.writer
                    .answer_once_written(&saved::file(), cmd.reply, answer);
            }
            answer => cmd.reply.send(answer),
        }
    }

    async fn change(&mut self, change: impl FnOnce(&mut Center) -> Vec<Out>) -> Answer {
        let out = change(&mut self.center);
        self.apply(out).await;
        Ok(nothing_to_say())
    }

    async fn dnd(&mut self, args: &Value) -> Answer {
        let on = bool_arg(args, "on").unwrap_or(!self.center.rules.holds.dnd);
        let for_s = seconds_asked(args)?;
        let length = match args::lenient_text(args, "until") {
            Some(UNTIL_MORNING) => Some(Length::Morning),
            Some(_) => return Err(CmdError::bad_request(format!("until: {UNTIL_MORNING}"))),
            None => for_s.map(Length::Seconds),
        };
        let until = match length {
            Some(Length::Morning) => next_morning(&self.wall_time()),
            Some(Length::Seconds(seconds)) => Some(util::now_whole_s().saturating_add(seconds)),
            None => None,
        };
        self.center.dnd_for = length;
        self.dnd_from = args::lenient_text(args, "from")
            .unwrap_or_default()
            .to_string();
        self.change(|center| center.set_dnd(on, until, Instant::now()))
            .await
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
        let urgency = args
            .get("urgency")
            .and_then(Value::as_i64)
            .unwrap_or(note::NORMAL);
        let shows_in_quiet =
            urgency == note::CRITICAL || bool_arg(args, "shows_in_quiet").unwrap_or(false);
        let post = Post {
            app: text("app"),
            summary: text("summary"),
            body: text("body"),
            icon: text("icon"),
            icon_wearer: note::icon_wearer(&desktop::installed_apps(), text("icon")),
            urgency,
            key: args::lenient_text(args, "key"),
            transient: bool_arg(args, "transient").unwrap_or(false),
            silent: bool_arg(args, "suppress_sound").unwrap_or(false),
            flashes: bool_arg(args, "flashes").unwrap_or(true),
            no_toast: bool_arg(args, "no_toast").unwrap_or(false),
            actions: &actions,
            answer_to: args::lenient_text(args, "answer_to").filter(|_| from_a_module),
            closed_to: args::lenient_text(args, "closed_to").filter(|_| from_a_module),
            origin: if from_a_module {
                Origin::Mars {
                    shows_in_quiet,
                    said_to_others: Said::asked(&args["said_to_others"]),
                }
            } else {
                Origin::named(text("app"), text("icon"))
            },
        };
        let note = self.center.post(&post, util::now_s());
        let id = note.id;
        if !self.center.keeps(id) {
            self.count(&note.origin);
        }
        self.catch_up().await;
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
                    "toggle" => !self.center.rules.holds.dnd,
                    word => word == "on",
                };
                self.dnd_from.clear();
                self.center.dnd_for = None;
                self.center.set_dnd(on, None, Instant::now())
            }
            Some("clear") => self.center.clear(None),
            _ => Vec::new(),
        };
        self.apply(out).await;
    }
}
