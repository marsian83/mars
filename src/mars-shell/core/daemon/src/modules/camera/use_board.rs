use serde_json::{Value, json};
use tokio::time::Instant;

use super::in_use::Use;
use crate::util::viewers::{HOLD, Moment, RecentViewers, Took, Viewer};

#[derive(Debug)]
struct Entry {
    viewer: Viewer,
    cameras: Vec<String>,
    started: Moment,
    ended: Option<Moment>,
}

#[derive(Debug, Default)]
pub(super) struct UseBoard {
    entries: Vec<Entry>,
    recent: RecentViewers,
}

impl UseBoard {
    pub(super) fn update(&mut self, uses: &[Use], now: Moment) {
        for entry in &mut self.entries {
            match uses
                .iter()
                .find(|using| using.viewer.key == entry.viewer.key)
            {
                Some(using) => {
                    entry.cameras.clone_from(&using.cameras);
                    entry.ended = None;
                }
                None => {
                    entry.ended.get_or_insert(now);
                }
            }
        }
        for using in uses {
            let shown = self
                .entries
                .iter()
                .any(|entry| entry.viewer.key == using.viewer.key);
            if !shown {
                self.entries.push(Entry {
                    viewer: using.viewer.clone(),
                    cameras: using.cameras.clone(),
                    started: now,
                    ended: None,
                });
            }
        }
    }

    pub(super) fn expire(&mut self, now: Instant) {
        let recent = &mut self.recent;
        self.entries.retain(|entry| match entry.ended {
            Some(ended) if now >= ended.at + HOLD => {
                recent.remember(&entry.viewer, ended, Took::Longer);
                false
            }
            _ => true,
        });
        self.recent.expire(now);
    }

    #[must_use]
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.entries
            .iter()
            .filter_map(|entry| entry.ended.map(|ended| ended.at + HOLD))
            .chain(self.recent.next_deadline())
            .min()
    }

    #[must_use]
    pub(super) fn view(&self, off: bool) -> Value {
        let apps: Vec<Value> = self
            .entries
            .iter()
            .map(|entry| {
                json!({
                    "key": entry.viewer.key, "name": entry.viewer.name,
                    "icon": entry.viewer.icon, "cameras": entry.cameras,
                    "since": entry.started.wall, "live": entry.ended.is_none(),
                })
            })
            .collect();
        json!({"apps": apps, "recent": self.recent.view(), "off": off})
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn using(name: &str) -> Use {
        Use {
            viewer: Viewer::named(name.to_string(), None),
            cameras: vec!["acpi:b".to_string()],
        }
    }

    fn at(start: Instant, seconds: u64) -> Moment {
        Moment {
            at: start + Duration::from_secs(seconds),
            wall: 0.0,
        }
    }

    fn shown(board: &UseBoard) -> Vec<(String, bool)> {
        board.view(false)["apps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|app| {
                let name = app["name"].as_str().unwrap().to_string();
                (name, app["live"].as_bool().unwrap())
            })
            .collect()
    }

    #[test]
    fn an_app_that_stops_is_held_then_recent() {
        let start = Instant::now();
        let mut board = UseBoard::default();
        board.update(&[using("Zen"), using("OBS")], at(start, 0));
        board.update(&[using("OBS")], at(start, 5));
        assert_eq!(shown(&board), [("Zen".into(), false), ("OBS".into(), true)]);
        assert_eq!(board.next_deadline(), Some(start + Duration::from_secs(8)));
        board.update(&[using("OBS")], at(start, 7));
        board.expire(start + Duration::from_secs(8));
        assert_eq!(shown(&board), [("OBS".into(), true)]);
        assert_eq!(board.view(false)["recent"][0]["name"], "Zen");
    }

    #[test]
    fn an_app_back_within_the_hold_goes_on_as_one_use() {
        let start = Instant::now();
        let mut board = UseBoard::default();
        board.update(&[using("Zen")], at(start, 0));
        board.update(&[], at(start, 1));
        board.update(&[using("Zen")], at(start, 2));
        board.expire(start + Duration::from_secs(30));
        assert_eq!(shown(&board), [("Zen".into(), true)]);
        assert_eq!(board.next_deadline(), None);
    }
}
