use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::super::pod::Pod;
use super::super::pw;
use super::super::pw::Dict;
use super::DeviceIn;

const ROUTE_UNAVAILABLE: i64 = 1;
const ROUTE_KEYS: [&str; 14] = [
    "",
    "index",
    "direction",
    "device",
    "name",
    "description",
    "priority",
    "available",
    "info",
    "profiles",
    "props",
    "devices",
    "profile",
    "save",
];

fn scalar(p: &Pod) -> Value {
    match p {
        Pod::Bool(b) => Value::Bool(*b),
        Pod::Id(v) => Value::from(*v),
        Pod::Int(v) => Value::from(*v),
        Pod::Long(v) => Value::from(*v),
        Pod::Float(v) => Value::from(f64::from(*v)),
        Pod::Double(v) => Value::from(*v),
        Pod::Str(s) => Value::String(s.clone()),
        _ => Value::Null,
    }
}

pub(crate) fn route_fields(route: &Pod) -> Map<String, Value> {
    let mut out = Map::new();
    if let Pod::Object { props, .. } = route {
        for (k, v) in props {
            let Some(name) = ROUTE_KEYS.get(*k as usize).filter(|n| !n.is_empty()) else {
                continue;
            };
            let value = match v {
                Pod::Struct(items) => Value::Array(items.iter().map(scalar).collect()),
                other => scalar(other),
            };
            out.insert(name.to_string(), value);
        }
    }
    out
}
pub(super) fn device_in(d: &pw::Device) -> DeviceIn {
    DeviceIn {
        props: d.props.clone(),
        routes: d.routes.iter().map(route_fields).collect(),
    }
}

pub(super) fn route_for<'a>(
    p: &Dict,
    routes: &'a [Map<String, Value>],
) -> Option<&'a Map<String, Value>> {
    let index = crate::util::py::int(p.get("card.profile.device")?)?;
    routes
        .iter()
        .find(|r| r.get("device").and_then(Value::as_i64) == Some(index))
}

pub(super) fn available(p: &Dict, routes: Option<&[Map<String, Value>]>) -> bool {
    let Some(routes) = routes.filter(|r| !r.is_empty()) else {
        return true;
    };
    if !p.contains_key("card.profile.device") {
        return true;
    }
    route_for(p, routes)
        .is_some_and(|r| r.get("available").and_then(Value::as_i64) != Some(ROUTE_UNAVAILABLE))
}

pub(super) fn info_of(route: &Map<String, Value>) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let Some(Value::Array(info)) = route.get("info") else {
        return out;
    };
    let pairs = info.get(1..).unwrap_or(&[]);
    let mut i = 0;
    while i + 1 < pairs.len() {
        if let Value::String(k) = &pairs[i] {
            out.insert(k.clone(), pairs[i + 1].clone());
        }
        i += 2;
    }
    out
}
