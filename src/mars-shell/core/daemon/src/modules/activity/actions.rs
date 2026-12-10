use serde_json::Value;
use serde_json::json;

use super::cgroup::pids_under;
use super::layout::Window;
use super::row::Action;
use super::row::Row;
use super::user_units::UserUnits;
use crate::mailbox::CmdError;
use crate::modules::hypr;

const ADDRESS_PREFIX: &str = "0x";
const CLOSED_BY_HYPRLAND: &str = "ok";

#[must_use]
pub(super) fn windows_of(clients: &Value) -> Vec<Window> {
    clients
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|client| {
            Some(Window {
                pid: u32::try_from(client.get("pid")?.as_i64()?).ok()?,
                address: client.get("address")?.as_str()?.to_string(),
                title: client
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                class: client
                    .get("class")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

pub(super) async fn current_windows() -> Vec<Window> {
    match hypr::socket::query("clients").await {
        Ok(clients) => windows_of(&clients),
        Err(error) => {
            log::debug!("no windows from Hyprland: {error}");
            Vec::new()
        }
    }
}

pub(super) fn id_arg(args: &Value) -> Result<&str, CmdError> {
    args.get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| CmdError::bad_request("id: a row's id".into()))
}

pub(super) fn row_with<'rows>(
    rows: &'rows [Row],
    id: &str,
    action: Action,
) -> Result<&'rows Row, CmdError> {
    let row = rows
        .iter()
        .find(|row| row.id == id)
        .ok_or_else(|| CmdError::not_found(format!("no row {id}")))?;
    if !row.actions.contains(&action) {
        return Err(CmdError::bad_request(format!(
            "{} can't {}",
            row.name,
            action.as_str()
        )));
    }
    Ok(row)
}

fn unit_failure(error: &zbus::Error) -> CmdError {
    CmdError::new("failed", error.to_string())
}

pub(super) async fn quit(units: &UserUnits, row: &Row) -> Result<Value, CmdError> {
    let cgroups = row.cgroups.clone();
    let pids = tokio::task::spawn_blocking(move || {
        cgroups
            .iter()
            .flat_map(|cgroup| pids_under(cgroup))
            .collect::<Vec<u32>>()
    })
    .await
    .map_err(|error| CmdError::new("failed", error.to_string()))?;
    let windows: Vec<Window> = current_windows()
        .await
        .into_iter()
        .filter(|window| pids.contains(&window.pid))
        .collect();
    if windows.is_empty() {
        if row.units.is_empty() {
            return Err(CmdError::not_found(format!(
                "{} has nothing running",
                row.name
            )));
        }
        let mut asked = Ok(());
        for unit in &row.units {
            asked = asked.and(units.terminate(unit).await);
        }
        asked.map_err(|error| unit_failure(&error))?;
        return Ok(json!({"closed": 0, "asked_to_end": true}));
    }
    let mut closed = Ok(());
    for window in &windows {
        closed = closed.and(close_window(&window.address).await);
    }
    closed?;
    Ok(json!({"closed": windows.len(), "asked_to_end": false}))
}

pub(super) async fn force_quit(units: &UserUnits, row: &Row) -> Result<Value, CmdError> {
    let mut stopped = Ok(());
    for unit in &row.units {
        stopped = stopped.and(units.kill(unit).await);
    }
    stopped.map_err(|error| unit_failure(&error))?;
    Ok(json!({}))
}

pub(super) async fn restart(units: &UserUnits, row: &Row) -> Result<Value, CmdError> {
    for unit in &row.units {
        units
            .restart(unit)
            .await
            .map_err(|error| CmdError::new("failed", error.to_string()))?;
    }
    Ok(json!({}))
}

pub(super) fn address_arg(args: &Value) -> Result<&str, CmdError> {
    args.get("address")
        .and_then(Value::as_str)
        .filter(|address| {
            address.strip_prefix(ADDRESS_PREFIX).is_some_and(|hex| {
                !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        })
        .ok_or_else(|| CmdError::bad_request("address: a window's address (0x...)".into()))
}

pub(super) async fn close_window(address: &str) -> Result<(), CmdError> {
    let code = format!("hl.dsp.window.close({{ window = 'address:{address}' }})");
    let answer = hypr::socket::dispatch(&code)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    if answer == CLOSED_BY_HYPRLAND {
        Ok(())
    } else {
        Err(CmdError::new("failed", answer))
    }
}
