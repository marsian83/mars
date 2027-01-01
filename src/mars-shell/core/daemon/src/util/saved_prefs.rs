use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use tokio::fs;
use tokio::task;

use crate::hub::{Follower, Hub};
use crate::util::atomic_file::{Link, write_atomically};

const PREFS_TOPIC: &str = "ui.prefs";

async fn saved(file: &Path) -> Map<String, Value> {
    let Ok(text) = fs::read_to_string(file).await else {
        return Map::new();
    };
    match serde_json::from_str(&text) {
        Ok(Value::Object(saved)) => saved,
        _ => Map::new(),
    }
}

fn prefs_under(hub: &Hub, prefix: &str) -> Map<String, Value> {
    let Some(Value::Object(prefs)) = hub.get(PREFS_TOPIC) else {
        return Map::new();
    };
    prefs
        .into_iter()
        .filter_map(|(key, value)| Some((key.strip_prefix(prefix)?.to_string(), value)))
        .collect()
}

pub struct SavedPrefs {
    file: PathBuf,
    prefix: &'static str,
    follower: Follower,
    written: Map<String, Value>,
}

impl SavedPrefs {
    pub async fn load(hub: &Hub, prefix: &'static str, file: PathBuf) -> SavedPrefs {
        let follower = hub.follow(&[PREFS_TOPIC]);
        let written = saved(&file).await;
        let set_since_start = prefs_under(hub, prefix);
        let missing: Map<String, Value> = written
            .iter()
            .filter(|(key, _)| !set_since_start.contains_key(*key))
            .map(|(key, value)| (format!("{prefix}{key}"), value.clone()))
            .collect();
        if !missing.is_empty() {
            hub.merge_state(PREFS_TOPIC, &Value::Object(missing));
        }
        SavedPrefs {
            file,
            prefix,
            follower,
            written,
        }
    }

    pub async fn changed(&mut self) {
        self.follower.changed_topics().await;
    }

    pub async fn save_if_changed(&mut self, hub: &Hub) {
        let current = prefs_under(hub, self.prefix);
        let set = current
            .iter()
            .any(|(key, value)| self.written.get(key) != Some(value));
        let unset: Vec<String> = self
            .written
            .keys()
            .filter(|key| !current.contains_key(*key))
            .cloned()
            .collect();
        if !set && unset.is_empty() {
            return;
        }
        let mut merged = saved(&self.file).await;
        for key in &unset {
            merged.remove(key);
        }
        merged.extend(current);
        match self.write(&merged).await {
            Ok(()) => self.written = merged,
            Err(e) => log::warn!("saving {}: {e}", self.file.display()),
        }
    }

    async fn write(&self, prefs: &Map<String, Value>) -> io::Result<()> {
        let text = serde_json::to_string(prefs).expect("a JSON object serialises");
        let file = self.file.clone();
        task::spawn_blocking(move || write_atomically(&file, text.as_bytes(), Link::WriteTarget))
            .await
            .map_err(io::Error::other)?
    }
}
