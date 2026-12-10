use serde_json::{Value, json};

use super::Row;
use super::activation::{Activation, activation};
use super::desk::DeskWindow;
use super::lineup::desktop_file;
use super::minimize_targets::IconSlots;
use super::pins::Pins;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::theme::settings_file::settings_path;
use crate::util::desktop;
use crate::util::icon_rect::IconRect;

const DONE: &str = "ok";
const MINIMIZED: &str = "true";
const NEW_WINDOW_ACTIONS: [&str; 2] = ["new-window", "new-empty-window"];

struct Starting {
    app: String,
    token: Option<String>,
    from: Option<IconRect>,
}

enum Request {
    Launch(Starting),
    NewWindow(Starting),
    Focus(String),
    Minimize(String),
    Close(Vec<String>),
}

impl Row {
    pub(super) async fn answer(&mut self, ctx: &Ctx, cmd: Cmd) {
        if cmd.verb == "dock.slots" {
            let placed = self.placed_icons(ctx, &cmd.args).await;
            return cmd.reply.send(placed);
        }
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
                    Activation::Launch => Request::Launch(self.starting(app, args)),
                    Activation::Focus(address) => Request::Focus(address),
                    Activation::Minimize(address) => Request::Minimize(address),
                })
            }
            "dock.new_window" => Ok(Request::NewWindow(self.starting(app_arg(args)?, args))),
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

    fn starting(&self, app: &str, args: &Value) -> Starting {
        Starting {
            app: app.to_string(),
            token: token_arg(args),
            from: self.slots.get(app).copied(),
        }
    }

    async fn placed_icons(&mut self, ctx: &Ctx, args: &Value) -> Result<Value, CmdError> {
        let slots = slots_arg(args)?;
        if slots != self.slots {
            self.slots = slots;
            self.aim_minimizing(ctx).await;
        }
        Ok(json!({}))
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
        self.aim_minimizing(ctx).await;
        Ok(json!({}))
    }
}

impl Request {
    async fn sent(self, hub: &Hub) -> Result<Value, CmdError> {
        match self {
            Request::Launch(starting) => {
                let desktop_id = desktop_file(&starting.app);
                asked(hub, "spawn.app", started(&desktop_id, None, starting)).await
            }
            Request::NewWindow(starting) => {
                let entry = installed(&starting.app).await?;
                let action = NEW_WINDOW_ACTIONS
                    .into_iter()
                    .find(|wanted| entry.actions.iter().any(|action| action.id == *wanted));
                asked(hub, "spawn.app", started(&entry.id, action, starting)).await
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

fn slots_arg(args: &Value) -> Result<IconSlots, CmdError> {
    let wrong = || CmdError::bad_request("rects: {app id: [x, y, w, h]} in logical pixels".into());
    let rects = args
        .get("rects")
        .and_then(Value::as_object)
        .ok_or_else(wrong)?;
    let slots: Option<IconSlots> = rects
        .iter()
        .map(|(app, rect)| Some((app.clone(), IconRect::of_json(rect)?)))
        .collect();
    slots.ok_or_else(wrong)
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

fn started(desktop_id: &str, action: Option<&str>, starting: Starting) -> Value {
    let mut args = json!({"desktop_id": desktop_id});
    if let Some(action) = action {
        args["action"] = Value::from(action);
    }
    if let Some(token) = starting.token {
        args["token"] = Value::String(token);
    }
    if let Some(icon) = starting.from {
        args["from"] = json!([icon.x, icon.y, icon.w, icon.h]);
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
