use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::pw::{self, Dict, Model};
use crate::modules::sounds::SYSTEM_SOUND_PROPERTY;

mod level;
mod naming;
#[cfg(test)]
mod naming_tests;
mod route;

use level::{app_level, mixer_level};
use naming::{first_non_empty, icon_of, label_of};
use route::{available, device_in, route_for};

#[cfg(test)]
pub(super) use level::cubic;
pub(super) use level::{Level, balance};
#[cfg(test)]
pub(super) use route::route_fields;

const LINK_DAEMON_BINARY: &str = "mars-link";
const LINK_GROUP_SHOWN: [&str; 2] = ["mars-link.together", "mars.microphone"];
const KEEPS_MICROPHONE_WARM: &str = "mars.microphone.warm";
const NODE_RUNNING: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Sink,
    Source,
    Stream,
    Recording,
}

impl Kind {
    fn class(self) -> &'static str {
        match self {
            Kind::Sink => pw::SINK,
            Kind::Source => pw::SOURCE,
            Kind::Stream => pw::STREAM,
            Kind::Recording => pw::RECORDING,
        }
    }

    #[must_use]
    pub(super) fn is_app(self) -> bool {
        matches!(self, Kind::Stream | Kind::Recording)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Endpoint {
    pub id: u32,
    pub kind: Kind,
    pub name: String,
    pub label: String,
    pub icon: &'static str,
    pub volume: f64,
    pub muted: bool,
    pub detail: String,
    pub icon_name: String,
    pub app_id: String,
    pub offered: bool,
    pub pid: Option<i64>,
    pub serial: Option<u64>,
    pub balance: f64,
    pub target: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct DeviceIn {
    pub props: Dict,
    pub routes: Vec<Map<String, Value>>,
}

fn name_of(value: &str) -> Option<String> {
    match serde_json::from_str::<Value>(value).ok()? {
        Value::Object(o) => o.get("name")?.as_str().map(String::from),
        _ => None,
    }
}

#[must_use]
pub(super) fn node_named(model: &Model, kind: Kind, name: &str) -> Option<u32> {
    model
        .nodes
        .iter()
        .find(|(_, n)| {
            prop(&n.props, "media.class") == kind.class() && prop(&n.props, "node.name") == name
        })
        .map(|(id, _)| *id)
}

#[must_use]
pub(super) fn muted(model: &Model, node: u32) -> bool {
    mixer_level(model, node).is_some_and(|level| level.muted)
}

fn default_id(model: &Model, kind: Kind) -> Option<u32> {
    let key = match kind {
        Kind::Sink => "default.audio.sink",
        Kind::Source => "default.audio.source",
        Kind::Stream | Kind::Recording => return None,
    };
    let entry = model.default_metadata.get(key)?;
    if entry.ty.as_deref() != Some("Spa:String:JSON") {
        return None;
    }
    let name = name_of(&entry.value)?;
    model
        .nodes
        .iter()
        .filter(|(_, n)| {
            !n.props
                .get("media.class")
                .is_some_and(|c| c.starts_with("Stream/"))
        })
        .find(|(_, n)| n.props.get("node.name") == Some(&name))
        .map(|(id, _)| *id)
}

fn prop<'a>(p: &'a Dict, k: &str) -> &'a str {
    p.get(k).map_or("", String::as_str)
}

fn endpoint(kind: Kind, id: u32, p: &Dict, dev: Option<&DeviceIn>) -> Endpoint {
    let empty = Dict::new();
    let dp = dev.map_or(&empty, |d| &d.props);
    let routes = dev.map(|d| d.routes.as_slice());
    let route = route_for(p, routes.unwrap_or(&[]));
    let mut e = Endpoint {
        id,
        kind,
        name: prop(p, "node.name").to_string(),
        label: label_of(kind, p, dp, route),
        icon: icon_of(kind, p, dp, route),
        volume: 0.0,
        muted: false,
        detail: String::new(),
        icon_name: String::new(),
        app_id: String::new(),
        offered: true,
        pid: None,
        serial: None,
        balance: 0.0,
        target: None,
    };
    if kind.is_app() {
        e.detail = prop(p, "media.name").to_string();
        e.icon_name = first_non_empty(&[
            prop(p, "application.icon-name"),
            prop(p, "application.process.binary"),
        ])
        .to_string();
        e.app_id = first_non_empty(&[
            prop(p, "application.id"),
            prop(p, "application.process.binary"),
        ])
        .to_string();
        e.pid = p.get("application.process.id").and_then(|s| s.parse().ok());
        e.serial = p.get("object.serial").and_then(|s| s.parse().ok());
    }
    let linking_devices =
        kind.is_app() && prop(p, "application.process.binary") == LINK_DAEMON_BINARY;
    e.offered = available(p, routes)
        && !linking_devices
        && (prop(p, "node.link-group").is_empty()
            || LINK_GROUP_SHOWN.contains(&prop(p, "node.name")))
        && prop(p, "node.name") != KEEPS_MICROPHONE_WARM
        && prop(p, "stream.capture.sink") != "true"
        && prop(p, SYSTEM_SOUND_PROPERTY) != "true";
    e
}

fn unique(items: &mut [Endpoint]) {
    let mut seen: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, e) in items.iter().enumerate() {
        seen.entry(e.label.clone()).or_default().push(i);
    }
    for same in seen.values().filter(|s| s.len() > 1) {
        for (n, i) in same.iter().enumerate() {
            items[*i].label = format!("{} {}", items[*i].label, n + 1);
        }
    }
}

pub(super) struct NodeIn<'a> {
    pub id: u32,
    pub props: &'a Dict,
    pub state: i32,
}

pub(super) fn endpoints(
    kind: Kind,
    nodes: &[NodeIn],
    devices: &BTreeMap<u32, DeviceIn>,
    default: Option<u32>,
    level: &dyn Fn(u32) -> Level,
) -> Vec<Endpoint> {
    let mut mine: Vec<&NodeIn> = nodes
        .iter()
        .filter(|n| prop(n.props, "media.class") == kind.class())
        .collect();
    mine.sort_by_key(|n| n.id);
    let mut out = Vec::new();
    for n in mine {
        if kind.is_app() && n.state != NODE_RUNNING {
            continue;
        }
        let dev_id = prop(n.props, "device.id");
        let dev = (!dev_id.is_empty() && dev_id.chars().all(|c| c.is_ascii_digit()))
            .then(|| dev_id.parse::<u32>().ok())
            .flatten()
            .and_then(|d| devices.get(&d));
        let mut e = endpoint(kind, n.id, n.props, dev);
        if e.offered || Some(e.id) == default {
            let Level { volume, muted } = level(e.id);
            (e.volume, e.muted) = (volume, muted);
            out.push(e);
        }
    }
    if !kind.is_app() {
        unique(&mut out);
    }
    out
}

#[derive(Default)]
pub(crate) struct Read {
    pub sinks: Vec<Endpoint>,
    pub sources: Vec<Endpoint>,
    pub streams: Vec<Endpoint>,
    pub recordings: Vec<Endpoint>,
    pub default_sink: Option<u32>,
    pub default_source: Option<u32>,
    pub level_sink: Level,
    pub level_source: Level,
}

fn target_name(model: &Model, target: &str) -> String {
    if !target.chars().all(|c| c.is_ascii_digit()) {
        return target.to_string();
    }
    model
        .nodes
        .values()
        .find(|n| prop(&n.props, "object.serial") == target)
        .map_or_else(
            || target.to_string(),
            |n| prop(&n.props, "node.name").to_string(),
        )
}

pub(super) fn read(model: &Model) -> Read {
    let devices: BTreeMap<u32, DeviceIn> = model
        .devices
        .iter()
        .map(|(id, d)| (*id, device_in(d)))
        .collect();
    let nodes: Vec<NodeIn> = model
        .nodes
        .iter()
        .map(|(id, n)| NodeIn {
            id: *id,
            props: &n.props,
            state: n.state,
        })
        .collect();
    let level = |id: u32| mixer_level(model, id).unwrap_or_default();
    let default_sink = default_id(model, Kind::Sink);
    let default_source = default_id(model, Kind::Source);
    let level_of_app = |id: u32| app_level(model, id).unwrap_or_default();
    let with_routing = |kind: Kind| {
        let mut apps = endpoints(kind, &nodes, &devices, None, &level_of_app);
        for app in &mut apps {
            app.balance = balance(model, app.id);
            app.target = model.targets.get(&app.id).map(|t| target_name(model, t));
        }
        apps
    };
    Read {
        sinks: endpoints(Kind::Sink, &nodes, &devices, default_sink, &level),
        sources: endpoints(Kind::Source, &nodes, &devices, default_source, &level),
        streams: with_routing(Kind::Stream),
        recordings: with_routing(Kind::Recording),
        default_sink,
        default_source,
        level_sink: default_sink.map(level).unwrap_or_default(),
        level_source: default_source.map(level).unwrap_or_default(),
    }
}
