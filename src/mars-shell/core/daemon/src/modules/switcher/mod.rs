mod event;
mod list;

use std::io;
use std::time::Duration;

use mars_core_proto::Kind;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::dock::{self, SteamGames};
use crate::modules::hypr::socket;
use crate::modules::windows;
use crate::util::desktop;
use event::{Ending, NOTHING_OPEN, SwitcherEvent};
use list::ListedWindow;

const TOPIC: &str = "switcher";
const POINT: &str = "switcher.point";
const PICK: &str = "switcher.pick";
const CANCEL: &str = "switcher.cancel";
const ANSWER_TIMEOUT: Duration = Duration::from_secs(1);
const DONE: &str = "ok";

pub struct Switcher;

impl Module for Switcher {
    fn id(&self) -> &'static str {
        "switcher"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, verb: &str, _args: &Value) -> Option<String> {
        (verb == POINT).then(|| verb.to_string())
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let (sender, mut events) = mpsc::unbounded_channel();
            ctx.spawn(dock::follow(sender, NOTHING_OPEN, event::event_of));
            let mut switcher = Open::default();
            ctx.state(TOPIC, json!(switcher.shown));
            loop {
                tokio::select! {
                    biased;
                    Some(event) = events.recv() => {
                        let before = switcher.shown.clone();
                        let mut heard = Some(event);
                        while let Some(event) = heard {
                            switcher.hear(&ctx, event).await;
                            heard = events.try_recv().ok();
                        }
                        if switcher.shown != before {
                            ctx.state(TOPIC, json!(switcher.shown));
                        }
                    }
                    cmd = ctx.cmd() => switcher.answer(&ctx, cmd).await,
                }
            }
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
struct Shown {
    open: bool,
    picked: bool,
    style: String,
    selected: String,
    windows: Vec<ListedWindow>,
}

#[derive(Debug, Default)]
struct Open {
    shown: Shown,
    addresses: Vec<String>,
    steam_games: SteamGames,
}

impl Open {
    async fn hear(&mut self, ctx: &Ctx, event: SwitcherEvent) {
        match event {
            SwitcherEvent::Show { at, addresses } => {
                let listed = self.listed(&addresses).await;
                self.addresses = addresses;
                match listed {
                    Ok(windows) => {
                        self.shown = Shown {
                            open: !windows.is_empty(),
                            picked: false,
                            style: style(ctx),
                            selected: self.addresses.get(at).cloned().unwrap_or_default(),
                            windows,
                        };
                    }
                    Err(error) => log::warn!("switcher: Hyprland: {error}"),
                }
            }
            SwitcherEvent::At(at) => {
                if let Some(address) = self.addresses.get(at) {
                    self.shown.selected.clone_from(address);
                }
            }
            SwitcherEvent::End(ending) => {
                self.shown.picked = self.shown.open && ending == Ending::Picked;
                self.shown.open = false;
            }
        }
    }

    async fn listed(&mut self, addresses: &[String]) -> io::Result<Vec<ListedWindow>> {
        let clients = socket::query_within("clients", ANSWER_TIMEOUT).await?;
        let windows = list::windows_at(&clients, addresses);
        let apps = tokio::task::spawn_blocking(desktop::installed_apps)
            .await
            .map_err(io::Error::other)?;
        self.steam_games.look_up_new(&windows, &apps).await;
        Ok(windows
            .into_iter()
            .map(|window| ListedWindow::of(window, &apps, &self.steam_games))
            .collect())
    }

    async fn answer(&self, ctx: &Ctx, cmd: Cmd) {
        let done = match self.asked_of_the_lua(ctx, &cmd.verb, &cmd.args) {
            Ok(code) => told(&code).await,
            Err(refused) => Err(refused),
        };
        cmd.reply.send(done);
    }

    fn asked_of_the_lua(&self, ctx: &Ctx, verb: &str, args: &Value) -> Result<String, CmdError> {
        ctx.acting()?;
        match verb {
            POINT => Ok(format!("mars_switch_point('{}')", self.address(args)?)),
            PICK => Ok(format!("mars_switch_pick('{}')", self.address(args)?)),
            CANCEL => Ok("mars_switch_cancel()".to_string()),
            _ => Err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    fn address(&self, args: &Value) -> Result<&str, CmdError> {
        let asked = args
            .get("address")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::bad_request("address: which window".to_string()))?;
        self.addresses
            .iter()
            .map(String::as_str)
            .find(|address| *address == asked)
            .ok_or_else(|| CmdError::not_found(format!("{asked} is not in the switcher")))
    }
}

fn style(ctx: &Ctx) -> String {
    ctx.hub
        .published(windows::TOPIC)
        .and_then(|windows| windows[windows::SWITCHER_CHOICE].as_str().map(String::from))
        .unwrap_or_else(|| windows::SWITCHERS.default.to_string())
}

async fn told(code: &str) -> Result<Value, CmdError> {
    let answer = socket::eval_within(code, ANSWER_TIMEOUT)
        .await
        .map_err(|error| CmdError::new("failed", format!("Hyprland: {error}")))?;
    if answer == DONE {
        Ok(json!({}))
    } else {
        Err(CmdError::new("failed", format!("Hyprland: {answer}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_it_lists_can_be_pointed_at_or_picked() {
        let open = Open {
            addresses: vec!["0xa".into()],
            ..Open::default()
        };
        assert_eq!(open.address(&json!({"address": "0xa"})).unwrap(), "0xa");
        let refused = |args: Value| open.address(&args).unwrap_err().code;
        assert_eq!(refused(json!({"address": "0xb') os.exit('"})), "not_found");
        assert_eq!(refused(json!({"address": 10})), "bad_request");
        assert_eq!(refused(json!({})), "bad_request");
    }
}
