use super::super::pw::{Model, Node, SOURCE};

const NODE_RUNNING: i32 = 3;
const SOURCE_CLASSES: [&str; 3] = [SOURCE, "Audio/Source/Virtual", "Audio/Duplex"];
const NODE_CLIENT: &str = "client.id";
const CLAIMED_PID: &str = "application.process.id";
const CLAIMED_NAME: &str = "application.name";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Reading {
    pub node: u32,
    pub client_pid: Option<u32>,
    pub claimed_pid: Option<u32>,
    pub claimed_name: Option<String>,
}

#[must_use]
pub(super) fn readings(model: &Model) -> Vec<Reading> {
    let mut readers: Vec<u32> = model
        .links
        .values()
        .filter(|link| is_source(model, link.from))
        .map(|link| link.to)
        .collect();
    readers.sort_unstable();
    readers.dedup();
    readers
        .into_iter()
        .filter_map(|node| reading(model, node))
        .collect()
}

#[must_use]
pub(super) fn sources_read_by(model: &Model, readers: &[u32]) -> Vec<u32> {
    let mut sources: Vec<u32> = model
        .links
        .values()
        .filter(|link| readers.contains(&link.to) && is_source(model, link.from))
        .map(|link| link.from)
        .collect();
    sources.sort_unstable();
    sources.dedup();
    sources
}

fn is_source(model: &Model, node: u32) -> bool {
    model.nodes.get(&node).is_some_and(|node| {
        node.props
            .get("media.class")
            .is_some_and(|class| SOURCE_CLASSES.contains(&class.as_str()))
    })
}

fn reading(model: &Model, id: u32) -> Option<Reading> {
    let node = model
        .nodes
        .get(&id)
        .filter(|node| node.state == NODE_RUNNING)?;
    let client_pid = number(node, NODE_CLIENT)
        .and_then(|client| model.clients.get(&client))
        .and_then(|client| client.pid);
    Some(Reading {
        node: id,
        client_pid,
        claimed_pid: number(node, CLAIMED_PID),
        claimed_name: node
            .props
            .get(CLAIMED_NAME)
            .filter(|name| !name.trim().is_empty())
            .cloned(),
    })
}

fn number(node: &Node, key: &str) -> Option<u32> {
    node.props.get(key).and_then(|value| value.parse().ok())
}
