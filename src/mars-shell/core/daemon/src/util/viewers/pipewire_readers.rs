use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::process::Command;

const DUMP: &str = "pw-dump";
const DUMP_WITHIN: Duration = Duration::from_secs(3);
const CLIENT_TYPE: &str = "PipeWire:Interface:Client";
const NODE_TYPE: &str = "PipeWire:Interface:Node";
const LINK_TYPE: &str = "PipeWire:Interface:Link";
const CLIENT_PID: &str = "pipewire.sec.pid";
const PORTAL_APP_ID: &str = "pipewire.access.portal.app_id";
const OWN_PID: &str = "application.process.id";
const NODE_CLIENT: &str = "client.id";
const NODE_DEVICE: &str = "api.v4l2.path";
const LINK_FROM: &str = "output-node-id";
const LINK_TO: &str = "input-node-id";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Reader {
    Process(u32),
    Sandboxed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Client(u32),
    Camera(PathBuf),
}

pub(crate) async fn reading_from(source: &Source) -> Vec<Reader> {
    let mut command = Command::new(DUMP);
    command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let Ok(Ok(output)) = tokio::time::timeout(DUMP_WITHIN, command.output()).await else {
        return Vec::new();
    };
    serde_json::from_slice::<Value>(&output.stdout)
        .map(|dump| readers(&dump, source))
        .unwrap_or_default()
}

#[must_use]
pub(crate) fn readers(dump: &Value, source: &Source) -> Vec<Reader> {
    let objects = dump.as_array().map_or(&[][..], Vec::as_slice);
    let clients: HashMap<u64, &Value> = objects
        .iter()
        .filter(|object| type_of(object) == CLIENT_TYPE)
        .filter_map(|client| Some((id_of(client)?, client)))
        .collect();
    let nodes: HashMap<u64, &Value> = objects
        .iter()
        .filter(|object| type_of(object) == NODE_TYPE)
        .filter_map(|node| Some((id_of(node)?, node)))
        .collect();
    let client_of = |node: u64| {
        let owner = number_in(prop(nodes.get(&node)?, NODE_CLIENT)?)?;
        clients.get(&owner).copied()
    };
    let gives = |node: u64| match source {
        Source::Client(pid) => {
            client_of(node).and_then(|client| pid_in(prop(client, CLIENT_PID)?)) == Some(*pid)
        }
        Source::Camera(device) => nodes
            .get(&node)
            .and_then(|node| prop(node, NODE_DEVICE)?.as_str())
            .is_some_and(|path| device == Path::new(path)),
    };
    let is_the_source = |reader: &Reader| matches!((source, reader), (Source::Client(source), Reader::Process(pid)) if source == pid);
    let mut seen = HashSet::new();
    objects
        .iter()
        .filter(|object| type_of(object) == LINK_TYPE)
        .filter(|link| info(link, LINK_FROM).is_some_and(gives))
        .filter_map(|link| reader_of(client_of(info(link, LINK_TO)?)?))
        .filter(|reader| !is_the_source(reader) && seen.insert(reader.clone()))
        .collect()
}

fn reader_of(client: &Value) -> Option<Reader> {
    let Some(app_id) = prop(client, PORTAL_APP_ID) else {
        return pid_in(prop(client, CLIENT_PID)?).map(Reader::Process);
    };
    match app_id.as_str().unwrap_or_default() {
        "" => pid_in(prop(client, OWN_PID)?).map(Reader::Process),
        sandboxed => Some(Reader::Sandboxed(sandboxed.to_string())),
    }
}

fn type_of(object: &Value) -> &str {
    object
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn id_of(object: &Value) -> Option<u64> {
    object.get("id").and_then(Value::as_u64)
}

fn prop<'dump>(object: &'dump Value, key: &str) -> Option<&'dump Value> {
    object.get("info")?.get("props")?.get(key)
}

fn info(object: &Value, key: &str) -> Option<u64> {
    object.get("info")?.get(key).and_then(Value::as_u64)
}

fn number_in(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn pid_in(value: &Value) -> Option<u32> {
    number_in(value).and_then(|pid| u32::try_from(pid).ok())
}

#[cfg(test)]
mod tests;
