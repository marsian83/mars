use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use super::mpris;
use super::streams::Stream;
use super::text;
use crate::util::process_stat;

const KEY_PREFIX: &str = "stream:";
const ANCESTRY_STEPS: usize = 16;
const PID_RETRY: Duration = Duration::from_secs(30);

pub(super) struct Endpoint {
    pub instance: String,
    pub identity: String,
    pub pid: Option<u32>,
    pub showable: bool,
    pub title: String,
    pub playing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HiddenSource {
    pub key: String,
    pub title: String,
    pub app: String,
    pub owner: String,
}

#[must_use]
pub(super) fn is_hidden_key(key: &str) -> bool {
    key.starts_with(KEY_PREFIX)
}

fn descends(pid: u32, ancestor: u32, parent_of: &impl Fn(u32) -> Option<u32>) -> bool {
    let mut pid = pid;
    for _ in 0..ANCESTRY_STEPS {
        if pid == ancestor {
            return true;
        }
        if pid <= 1 {
            return false;
        }
        let Some(parent) = parent_of(pid) else {
            return false;
        };
        pid = parent;
    }
    false
}

#[must_use]
pub(super) fn parent_in_proc(pid: u32) -> Option<u32> {
    process_stat::of(pid).map(|stat| stat.parent)
}

fn by_process(endpoints: &[Endpoint]) -> Vec<(u32, Vec<&Endpoint>)> {
    let mut groups: Vec<(u32, Vec<&Endpoint>)> = Vec::new();
    for endpoint in endpoints {
        let Some(pid) = endpoint.pid.filter(|pid| *pid != 0) else {
            continue;
        };
        match groups.iter_mut().find(|(group, _)| *group == pid) {
            Some((_, members)) => members.push(endpoint),
            None => groups.push((pid, vec![endpoint])),
        }
    }
    groups
}

fn undescribed(endpoints: &[&Endpoint], mine: &mut Vec<&Stream>) -> String {
    let mut suffix = String::new();
    for endpoint in endpoints {
        if mine.is_empty() || !endpoint.showable {
            continue;
        }
        if let Some(at) = mine
            .iter()
            .position(|s| text::same_source(&s.name, &endpoint.title))
        {
            let said = mine.remove(at);
            if suffix.is_empty() {
                suffix = text::wrapping(&said.name, &endpoint.title);
            }
        } else if endpoint.playing {
            mine.pop();
        }
    }
    suffix
}

#[must_use]
pub(super) fn hidden(
    endpoints: &[Endpoint],
    streams: &[Stream],
    parent_of: impl Fn(u32) -> Option<u32>,
) -> Vec<HiddenSource> {
    if streams.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (pid, members) in by_process(endpoints) {
        let mut mine: Vec<&Stream> = streams
            .iter()
            .filter(|s| descends(s.pid, pid, &parent_of))
            .collect();
        mine.sort_by_key(|s| s.serial);
        let suffix = undescribed(&members, &mut mine);
        let owner = members[0];
        out.extend(mine.into_iter().map(|s| HiddenSource {
            key: format!("{KEY_PREFIX}{}", s.serial),
            title: text::stream_title(&s.name, &suffix),
            app: owner.identity.clone(),
            owner: owner.instance.clone(),
        }));
    }
    out
}

#[derive(Default)]
pub(super) struct EndpointPids {
    asked: HashMap<String, (Option<u32>, Instant)>,
}

impl EndpointPids {
    pub(super) async fn pid(&mut self, conn: &zbus::Connection, instance: &str) -> Option<u32> {
        if let Some((pid, at)) = self.asked.get(instance)
            && (pid.is_some() || at.elapsed() < PID_RETRY)
        {
            return *pid;
        }
        let pid = mpris::endpoint_pid(conn, instance).await;
        self.asked
            .insert(instance.to_string(), (pid, Instant::now()));
        pid
    }

    pub(super) fn forget(&mut self, instance: &str) {
        self.asked.remove(instance);
    }
}

#[cfg(test)]
mod goldens {
    use std::collections::HashMap;

    use serde_json::{Value, json};

    use super::*;

    const GOLDENS: &str = include_str!("../../../../goldens/media_panel.jsonl");

    fn endpoints(case: &Value) -> Vec<Endpoint> {
        case["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| Endpoint {
                instance: e["instance"].as_str().unwrap().to_string(),
                identity: e["app"].as_str().unwrap().to_string(),
                pid: e["pid"].as_u64().map(|p| u32::try_from(p).unwrap()),
                showable: matches!(e["status"].as_str(), Some("Playing" | "Paused"))
                    && !e["title"].as_str().unwrap().is_empty(),
                title: e["title"].as_str().unwrap().to_string(),
                playing: e["status"] == "Playing",
            })
            .collect()
    }

    fn streams(case: &Value) -> Vec<Stream> {
        case["streams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| Stream {
                serial: s["serial"].as_i64().unwrap(),
                pid: u32::try_from(s["pid"].as_u64().unwrap()).unwrap(),
                name: s["name"].as_str().unwrap().to_string(),
            })
            .collect()
    }

    #[test]
    fn hidden_sources_against_their_python() {
        let mut checked = 0;
        for line in GOLDENS.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case["case"] != "hidden" {
                continue;
            }
            let parents: HashMap<u32, u32> = case["parents"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| {
                    (
                        k.parse().unwrap(),
                        u32::try_from(v.as_u64().unwrap()).unwrap(),
                    )
                })
                .collect();
            let got: Vec<Value> = hidden(&endpoints(&case), &streams(&case), |pid| {
                parents.get(&pid).copied()
            })
            .into_iter()
            .map(|h| json!({"key": h.key, "title": h.title, "app": h.app, "owner": h.owner}))
            .collect();
            assert_eq!(Value::from(got), case["out"], "{case}");
            checked += 1;
        }
        assert_eq!(checked, 64);
    }
}
