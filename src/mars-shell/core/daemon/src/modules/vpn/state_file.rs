use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;
use std::process;

use serde::Serialize;
use serde_json::ser::PrettyFormatter;
use serde_json::{Map, Value};

use super::model::Paths;
use crate::util::now_s;

pub(super) type Changes = Vec<(&'static str, Value)>;

fn readable_state(path: &Path) -> Option<Map<String, Value>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(error) if error.kind() == ErrorKind::NotFound => Some(Map::new()),
        Err(_) => None,
    }
}

fn as_python_writes_it(state: &Map<String, Value>) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut writer =
        serde_json::Serializer::with_formatter(&mut out, PrettyFormatter::with_indent(b" "));
    state.serialize(&mut writer).map_err(io::Error::other)?;
    Ok(out)
}

pub(super) fn save_state(paths: &Paths, changes: Changes) -> io::Result<Map<String, Value>> {
    let path = paths.state();
    let kept = readable_state(&path);
    let unreadable = kept.is_none();
    let mut state = kept.unwrap_or_default();
    for (key, value) in changes {
        state.insert(key.to_string(), value);
    }
    state.retain(|_, value| !value.is_null());
    fs::create_dir_all(&paths.state_dir)?;
    let temporary = path.with_extension(format!("{}.tmp", process::id()));
    fs::write(&temporary, as_python_writes_it(&state)?)?;
    if unreadable {
        let aside = path.with_file_name(format!("vpn.json.unreadable-{}", now_s().floor()));
        fs::rename(&path, aside)?;
    }
    fs::rename(&temporary, &path)?;
    Ok(state)
}
