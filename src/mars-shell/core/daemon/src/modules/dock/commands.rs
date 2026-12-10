use serde_json::{Value, json};

use super::Row;
use super::activation::{Activation, activation};
use super::desk::DeskWindow;
use super::lineup::desktop_file;
use super::pins::Pins;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::theme::settings_file::settings_path;
use crate::util::desktop;

const DONE: &str = "ok";
const MINIMIZED: &str = "true";
const NEW_WINDOW_ACTIONS: [&str; 2] = ["new-window", "new-empty-window"];

enum Request {
    Launch { app: String, token: Option<String> },
    NewWindow { app: String, token: Option<String> },
    Focus(String),
    Minimize(String),
    Close(Vec<String>),
}

impl Row {
    pub(super) async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) {
        if let Err(refused) = ctx.acting() {
            return cmd.reply.err(refused);
        }
        match cmd.verb.as_str() {
            "dock.pin" | "dock.unpin" => {
                let done = self.repinned(ctx, &cmd.verb, &cmd.args).await;
                cmd.reply.send(done);
            }
            verb => match self.request_for(verb, &cmd.args) {
                Ok(request) => {
                    let hub = ctx.hub.clone();
                    ctx.spawn(async move { cmd.reply.send(request.sent(&hub).await) });
                }
                Err(refused) => cmd.reply.err(refused),
            },
        }
    }

    fn request_for(&self, verb: &str, args: &Value) -> Result<Request, CmdError> {
        match verb {
            "dock.activate" => {
                let app = app_arg(args)?;
                let windows = self
                    .apps
                    .iter()
                    .find(|listed| listed.id == app)
                    .map_or(&[][..], |listed| listed.windows.as_slice());
                Ok(match activation(windows, &self.minimized) {
                    Activation::Launch => Request::Launch {
                        app: app.to_string(),
                        token: token_arg(args),
                    },
                    Activation::Focus(address) => Request::Focus(address),
                })
            }
            "dock.new_window" => Ok(Request::NewWindow {
                app: app_arg(args)?.to_string(),
                token: token_arg(args),
            }),
            "dock.focus" => Ok(Request::Focus(self.window_here(args)?.address.clone())),
            "dock.minimize" => Ok(Request::Minimize(self.window_here(args)?.address.clone())),
            "dock.close" => Ok(Request::Close(vec![
                self.window_here(args)?.address.clone(),
            ])),
            "dock.quit" => {
                let app = app_arg(args)?;
                let addresses = self
                    .apps
                    .iter()
                    .filter(|listed| listed.id == app)
                    .flat_map(|listed| &listed.windows)
                    .map(|window| window.address.clone())
                    .collect();
                Ok(Request::Close(addresses))
            }
            other => Err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    fn window_here(&self, args: &Value) -> Result<&DeskWindow, CmdError> {
        let address = args
            .get("address")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::bad_request("address: a window's address (0x...)".into()))?;
        self.apps
            .iter()
            .flat_map(|listed| &listed.windows)
            .find(|window| window.address == address)
            .ok_or_else(|| CmdError::not_found(format!("no window {address} in the dock")))
    }

    async fn repinned(&mut self, ctx: &Ctx, verb: &str, args: &Value) -> Result<Value, CmdError> {
        let app = app_arg(args)?.to_string();
        let settings = settings_path();
        let mut pins = Pins::read(&settings).await;
        if verb == "dock.pin" {
            let at = index_arg(args)?;
            installed(&app).await?;
            pins.pin(&app, at);
        } else {
            pins.unpin(&app);
        }
        self.pins = tokio::task::spawn_blocking(move || pins.write(&settings).map(|()| pins))
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))?
            .map_err(|error| CmdError::new("failed", error.to_string()))?;
        if let Err(error) = self.read_desk().await {
            log::warn!("dock: Hyprland: {error}");
        }
        self.publish(ctx);
        Ok(json!({}))
    }
}

impl Request {
    async fn sent(self, hub: &Hub) -> Result<Value, CmdError> {
        match self {
            Request::Launch { app, token } => {
                asked(hub, "spawn.app", started(&desktop_file(&app), None, token)).await
            }
            Request::NewWindow { app, token } => {
                let entry = installed(&app).await?;
                let action = NEW_WINDOW_ACTIONS
                    .into_iter()
                    .find(|wanted| entry.actions.iter().any(|action| action.id == *wanted));
                asked(hub, "spawn.app", started(&entry.id, action, token)).await
            }
            Request::Focus(address) => {
                asked(hub, "hypr.focus_window", json!({"address": address})).await
            }
            Request::Minimize(address) => minimized(&address).await,
            Request::Close(addresses) => {
                for address in addresses {
                    closed(&address).await?;
                }
                Ok(json!({}))
            }
        }
    }
}

fn app_arg(args: &Value) -> Result<&str, CmdError> {
    args.get("app")
        .and_then(Value::as_str)
        .filter(|app| !app.is_empty())
        .ok_or_else(|| CmdError::bad_request("app: a desktop id without .desktop".into()))
}

fn token_arg(args: &Value) -> Option<String> {
    args.get("token")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn index_arg(args: &Value) -> Result<Option<usize>, CmdError> {
    let Some(index) = args.get("index") else {
        return Ok(None);
    };
    index
        .as_u64()
        .and_then(|index| usize::try_from(index).ok())
        .map(Some)
        .ok_or_else(|| CmdError::bad_request("index: a place in the pinned apps, from 0".into()))
}

async fn installed(app: &str) -> Result<desktop::Entry, CmdError> {
    let file = desktop_file(app);
    let found =
        tokio::task::spawn_blocking(move || desktop::installed_apps().entry(&file).cloned())
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))?;
    found.ok_or_else(|| CmdError::not_found(format!("no app {app} is installed")))
}

fn started(desktop_id: &str, action: Option<&str>, token: Option<String>) -> Value {
    let mut args = json!({"desktop_id": desktop_id});
    if let Some(action) = action {
        args["action"] = Value::from(action);
    }
    if let Some(token) = token {
        args["token"] = Value::String(token);
    }
    args
}

async fn asked(hub: &Hub, verb: &str, args: Value) -> Result<Value, CmdError> {
    hub.ask(verb, args)
        .await
        .map_err(|_| CmdError::unavailable(format!("{verb} gave no answer")))?
}

async fn minimized(address: &str) -> Result<Value, CmdError> {
    let code = format!(
        "local float = hl.plugin and hl.plugin.mars_float \
         if float then return float.minimize('{address}') end \
         return false"
    );
    let answer = socket::lua_returned(&code)
        .await
        .map_err(|error| CmdError::new("failed", format!("Hyprland: {error}")))?;
    if answer == MINIMIZED {
        Ok(json!({}))
    } else {
        Err(CmdError::new(
            "failed",
            format!("{address} wasn't minimized"),
        ))
    }
}

async fn closed(address: &str) -> Result<(), CmdError> {
    let code = format!("hl.dsp.window.close({{ window = 'address:{address}' }})");
    let answer = socket::dispatch(&code)
        .await
        .map_err(|error| CmdError::new("failed", format!("Hyprland: {error}")))?;
    if answer == DONE {
        Ok(())
    } else {
        Err(CmdError::new("failed", format!("Hyprland: {answer}")))
    }
}
