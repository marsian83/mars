use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};

use super::added_entry::added_entry_text;
use super::autostart_file::{ENTRY_GROUP, HIDDEN};
use super::found::{Found, found};
use super::listed::{Listed, listed};
use super::places::Places;
use crate::mailbox::CmdError;
use crate::util;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::desktop::{AppIndex, Entry};
use crate::util::kept_lines::KeptLines;

const HIDDEN_ON: &str = "true";

fn off_stub() -> String {
    format!("[{ENTRY_GROUP}]\n{HIDDEN}={HIDDEN_ON}\n")
}

#[must_use]
pub(super) fn list(places: &Places, apps: &AppIndex) -> Value {
    let found = found(places);
    let mut entries: Vec<Listed<'_>> = found
        .iter()
        .filter_map(|item| listed(item, places, apps))
        .collect();
    entries.sort_by_cached_key(|entry| entry.name(places).to_lowercase());
    let entries: Vec<Value> = entries
        .iter()
        .map(|entry| entry.to_json(places, apps))
        .collect();
    json!({"entries": entries})
}

#[must_use]
pub(super) fn apps(places: &Places, apps: &AppIndex) -> Value {
    let found = found(places);
    let taken: HashSet<String> = found
        .iter()
        .filter(|item| item.user.is_some() || listed(item, places, apps).is_some())
        .flat_map(Found::desktop_ids)
        .collect();
    let mut offered: Vec<&Entry> = apps
        .entries()
        .iter()
        .filter(|app| {
            !app.exec.is_empty() && app.should_show(&places.desktops) && !taken.contains(&app.id)
        })
        .collect();
    offered.sort_by_cached_key(|app| app.name.to_lowercase());
    let offered: Vec<Value> = offered
        .into_iter()
        .map(|app| json!({"id": app.id, "name": app.name, "icon": app.icon}))
        .collect();
    json!({"apps": offered})
}

pub(super) fn set(places: &Places, apps: &AppIndex, id: &str, on: bool) -> Result<bool, CmdError> {
    let found = found(places);
    let entry = listed_named(&found, places, apps, id)?;
    if entry.on == on {
        return Ok(false);
    }
    let system_backed = !entry.found.system.is_empty();
    match &entry.found.user {
        Some(_) if on && !entry.installed => {
            return Err(CmdError::new(
                "refused",
                format!("{} is not installed", entry.name(places)),
            ));
        }
        Some(user) if on && (user.is_stub() || (system_backed && !entry.copy_runs(places))) => {
            util::remove_if_present(&user.path).map_err(|error| failed_on(&user.path, &error))?;
        }
        Some(user) => set_hidden(&user.path, (!on).then_some(HIDDEN_ON))?,
        None => write_off_stub(&places.user.join(id))?,
    }
    Ok(true)
}

pub(super) fn set_app(
    places: &Places,
    apps: &AppIndex,
    app_id: &str,
    on: bool,
) -> Result<bool, CmdError> {
    let found = found(places);
    let entries: Vec<Listed<'_>> = found
        .iter()
        .filter_map(|item| listed(item, places, apps))
        .filter(|entry| entry.app(places, apps).is_some_and(|app| app.id == app_id))
        .collect();
    if !on {
        let mut changed = false;
        for entry in entries.iter().filter(|entry| entry.on) {
            changed |= set(places, apps, &entry.found.name, false)?;
        }
        return Ok(changed);
    }
    if entries.iter().any(|entry| entry.on) {
        return Ok(false);
    }
    let named = entries.iter().find(|entry| entry.found.name == app_id);
    let to_switch_on = named
        .filter(|entry| entry.installed)
        .or_else(|| entries.iter().find(|entry| entry.installed))
        .or(named);
    match to_switch_on {
        Some(entry) => set(places, apps, &entry.found.name, true),
        None => add(places, apps, app_id).map(|_| true),
    }
}

pub(super) fn add(places: &Places, apps: &AppIndex, app_id: &str) -> Result<Value, CmdError> {
    let app = apps
        .entry(app_id)
        .filter(|app| app.should_show(&places.desktops))
        .ok_or_else(|| CmdError::not_found(format!("no app {app_id}")))?;
    let path = places.user.join(&app.id);
    if fs::symlink_metadata(&path).is_ok() {
        return Err(CmdError::new(
            "already",
            format!("{} already has an entry at login", app.name),
        ));
    }
    let text = added_entry_text(app);
    write_atomically(&path, text.as_bytes(), Link::Replace)
        .map_err(|error| failed_on(&path, &error))?;
    Ok(json!({"id": app.id}))
}

pub(super) fn remove(places: &Places, apps: &AppIndex, id: &str) -> Result<(), CmdError> {
    let found = found(places);
    let entry = listed_named(&found, places, apps, id)?;
    let Some(user) = entry.found.user.as_ref().filter(|_| entry.removable()) else {
        let name = entry.name(places);
        return Err(CmdError::new(
            "refused",
            format!("{name} can only be switched off"),
        ));
    };
    if entry.found.system.is_empty() {
        util::remove_if_present(&user.path).map_err(|error| failed_on(&user.path, &error))
    } else {
        write_off_stub(&user.path)
    }
}

fn write_off_stub(path: &Path) -> Result<(), CmdError> {
    write_atomically(path, off_stub().as_bytes(), Link::Replace)
        .map_err(|error| failed_on(path, &error))
}

fn listed_named<'found>(
    found: &'found [Found],
    places: &Places,
    apps: &AppIndex,
    id: &str,
) -> Result<Listed<'found>, CmdError> {
    found
        .iter()
        .find(|item| item.name == id)
        .and_then(|item| listed(item, places, apps))
        .ok_or_else(|| CmdError::not_found(format!("{id} does not open at login")))
}

pub(super) fn set_hidden(path: &Path, hidden: Option<&str>) -> Result<(), CmdError> {
    let mut lines = KeptLines::read(path)
        .map_err(|error| failed_on(path, &error))?
        .ok_or_else(|| CmdError::not_found(format!("{} is gone", path.display())))?;
    lines.set(ENTRY_GROUP, HIDDEN, hidden);
    write_atomically(path, lines.text().as_bytes(), Link::Replace)
        .map_err(|error| failed_on(path, &error))
}

fn failed_on(path: &Path, error: &io::Error) -> CmdError {
    CmdError::new("failed", format!("{}: {error}", path.display()))
}
