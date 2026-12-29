use std::sync::Arc;

use serde_json::{Value, json};

use super::Row;
use super::activation::{Activation, activation};
use super::desk::{self, DeskWindow};
use super::minimize_targets::IconSlots;
use super::named::desktop_file;
use super::pins::Pins;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::launch;
use crate::modules::spawn;
use crate::modules::theme::settings_file::settings_path;
use crate::util::desktop::{self, AppIndex};
use crate::util::icon_rect::IconRect;

const DONE: &str = "ok";
const MINIMIZED: &str = "true";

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
                Ok(Request::Minimize(address)) => {
                    let done = minimized(&address).await;
                    if done.is_ok() {
                        self.minimized.set(&address, true);
                    }
                    cmd.reply.send(done);
                }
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

    fn kept_at(&self, app: &str, at: Option<usize>) -> Option<String> {
        self.apps
            .iter()
            .filter(|listed| listed.pinned && listed.id != app)
            .nth(at?)
            .map(|listed| listed.id.clone())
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
            let before = self.kept_at(&app, index_arg(args)?);
            installed(&*installed_apps().await?, &app)?;
            pins.pin(&app, before.as_deref());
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
                let apps = installed_apps().await?;
                let entry = installed(&apps, &starting.app)?;
                let action = if has_windows(&apps, entry).await? {
                    spawn::new_window_action(entry)
                } else {
                    None
                };
                if action.is_some() && launch::bring_back_minimized(hub, &entry.id).await {
                    return Ok(json!({}));
                }
                asked(hub, "spawn.app", started(&entry.id, action, starting)).await
            }
            Request::NewWindow(starting) => {
                let apps = installed_apps().await?;
                let entry = installed(&apps, &starting.app)?;
                let action = spawn::new_window_action(entry);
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
    let rects = args.get("rects").cloned().unwrap_or_default();
    serde_json::from_value(rects).map_err(|_| {
        CmdError::bad_request("rects: {app id: [x, y, w, h]} in logical pixels".into())
    })
}

fn index_arg(args: &Value) -> Result<Option<usize>, CmdError> {
    let Some(index) = args.get("index") else {
        return Ok(None);
    };
    index
        .as_u64()
        .and_then(|index| usize::try_from(index).ok())
        .map(Some)
        .ok_or_else(|| {
            CmdError::bad_request("index: a place among the kept apps shown, from 0".into())
        })
}

async fn installed_apps() -> Result<Arc<AppIndex>, CmdError> {
    tokio::task::spawn_blocking(desktop::installed_apps)
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))
}

fn installed<'apps>(apps: &'apps AppIndex, app: &str) -> Result<&'apps desktop::Entry, CmdError> {
    apps.entry(&desktop_file(app))
        .ok_or_else(|| CmdError::not_found(format!("no app {app} is installed")))
}

async fn has_windows(apps: &AppIndex, entry: &desktop::Entry) -> Result<bool, CmdError> {
    let clients = socket::query("clients")
        .await
        .map_err(|error| CmdError::new("failed", format!("Hyprland: {error}")))?;
    Ok(desk::classes_anywhere(&clients).iter().any(|class| {
        apps.entry_for(class)
            .is_some_and(|owner| owner.id == entry.id)
    }))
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
        args["from"] = json!(icon);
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

#[cfg(test)]
mod tests {
    use super::super::lineup::DockApp;
    use super::*;

    fn app(id: &str, pinned: bool) -> DockApp {
        DockApp {
            id: id.into(),
            name: id.into(),
            icon: String::new(),
            pinned,
            windows: Vec::new(),
        }
    }

    fn row_of(apps: Vec<DockApp>) -> Row {
        let mut row = Row::new(Pins::default());
        row.apps = apps;
        row
    }

    #[test]
    fn a_place_among_the_kept_apps_shown_names_the_app_it_goes_before() {
        let row = row_of(vec![
            app("a", true),
            app("b", true),
            app("c", true),
            app("running", false),
        ]);
        assert_eq!(row.kept_at("x", Some(0)).as_deref(), Some("a"));
        assert_eq!(row.kept_at("x", Some(2)).as_deref(), Some("c"));
        assert_eq!(row.kept_at("x", Some(3)), None);
        assert_eq!(row.kept_at("x", None), None);
    }

    #[test]
    fn the_app_being_placed_does_not_count_as_a_place() {
        let row = row_of(vec![app("a", true), app("b", true), app("c", true)]);
        assert_eq!(row.kept_at("a", Some(0)).as_deref(), Some("b"));
        assert_eq!(row.kept_at("a", Some(2)), None);
        assert_eq!(row.kept_at("c", Some(2)), None);
    }
}
