use serde_json::{Value, json};

use super::commands::{
    LUA_TRUE, Starting, asked, installed, installed_apps, plugin_says, started, windows_of_entry,
};
use super::desk;
use super::named::desktop_file;
use crate::hub::Hub;
use crate::mailbox::{CmdError, Reply};
use crate::modules::launch::lua_string;
use crate::modules::spawn;

const LET_GO_OVER: &str = "local float = hl.plugin and hl.plugin.mars_float \
    if float and float.aimed then return float.aimed() end \
    return ''";

pub(super) struct LetGo {
    pub(super) starting: Starting,
    pub(super) shown_window: Option<String>,
}

enum Outcome {
    OverNoPlace,
    WindowPut,
    AppStarts(Value),
}

impl LetGo {
    pub(super) async fn opened(self, hub: &Hub, reply: Reply) {
        match self.outcome(hub).await {
            Ok(Outcome::OverNoPlace) => reply.send(Ok(json!({"opened": false}))),
            Ok(Outcome::WindowPut) => reply.send(Ok(json!({"opened": true}))),
            Ok(Outcome::AppStarts(launch)) => {
                reply.send(Ok(json!({"opened": true})));
                if let Err(error) = asked(hub, "spawn.app", launch).await {
                    log::warn!("dock: {}", error.msg);
                }
            }
            Err(refused) => reply.err(refused),
        }
    }

    async fn outcome(self, hub: &Hub) -> Result<Outcome, CmdError> {
        let place = plugin_says(LET_GO_OVER).await?;
        if place.is_empty() {
            return Ok(Outcome::OverNoPlace);
        }
        let desktop_id = desktop_file(&self.starting.app);
        let apps = installed_apps().await?;
        let (action, open_window) = match installed(&apps, &self.starting.app) {
            Ok(entry) => {
                let windows = windows_of_entry(&apps, entry).await?;
                let action = spawn::new_window_action(entry).filter(|_| !windows.is_empty());
                (action, desk::last_used(&windows))
            }
            Err(not_installed) => (None, Some(self.shown_window.ok_or(not_installed)?)),
        };
        if let (None, Some(address)) = (action, open_window) {
            put(&address, &place).await?;
            asked(hub, "hypr.focus_window", json!({"address": address})).await?;
            return Ok(Outcome::WindowPut);
        }
        let launch = started(&desktop_id, action, self.starting, Some(place));
        Ok(Outcome::AppStarts(launch))
    }
}

pub(super) async fn aimed(args: &Value) -> Result<Value, CmdError> {
    let on = args
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request("on: true or false".into()))?;
    plugin_says(&format!(
        "local float = hl.plugin and hl.plugin.mars_float \
         if float and float.aim then float.aim({on}) end \
         return ''"
    ))
    .await?;
    Ok(json!({}))
}

async fn put(address: &str, place: &str) -> Result<(), CmdError> {
    let answer = plugin_says(&format!(
        "return hl.plugin.mars_float.put({}, {})",
        lua_string(address),
        lua_string(place)
    ))
    .await?;
    if answer == LUA_TRUE {
        Ok(())
    } else {
        Err(CmdError::new("failed", format!("{address} wasn't moved")))
    }
}
