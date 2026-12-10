use serde_json::{Value, json};
use tokio::time::Instant;

use super::recent::{HOLD, Moment, RecentViewers, Took};
use super::viewer::Viewer;

#[derive(Debug, PartialEq, Eq)]
pub struct Use {
    pub viewer: Viewer,
    pub on: Vec<String>,
}

#[derive(Debug)]
struct Entry {
    viewer: Viewer,
    on: Vec<String>,
    started: Moment,
    ended: Option<Moment>,
}

impl Entry {
    fn to_json(&self) -> Value {
        json!({
            "key": self.viewer.key, "name": self.viewer.name, "icon": self.viewer.icon,
            "since": self.started.wall, "live": self.ended.is_none(),
        })
    }
}

#[derive(Debug, Default)]
pub struct UseBoard {
    entries: Vec<Entry>,
    recent: RecentViewers,
}

impl UseBoard {
    pub fn update(&mut self, uses: &[Use], now: Moment) {
        for entry in &mut self.entries {
            match uses
                .iter()
                .find(|using| using.viewer.key == entry.viewer.key)
            {
                Some(using) => {
                    entry.on.clone_from(&using.on);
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
                    on: using.on.clone(),
                    started: now,
                    ended: None,
                });
            }
        }
    }

    pub fn expire(&mut self, now: Instant) {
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
    pub fn next_deadline(&self) -> Option<Instant> {
        self.entries
            .iter()
            .filter_map(|entry| entry.ended.map(|ended| ended.at + HOLD))
            .chain(self.recent.next_deadline())
            .min()
    }

    #[must_use]
    pub fn apps(&self) -> Vec<Value> {
        self.entries.iter().map(Entry::to_json).collect()
    }

    #[must_use]
    pub fn apps_with_uses(&self, uses_key: &str) -> Vec<Value> {
        self.entries
            .iter()
            .map(|entry| {
                let mut app = entry.to_json();
                app[uses_key] = json!(entry.on);
                app
            })
            .collect()
    }

    #[must_use]
    pub fn recent(&self) -> Vec<Value> {
        self.recent.view()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn using(name: &str) -> Use {
        Use {
            viewer: Viewer::named(name.to_string(), None),
            on: vec!["acpi:b".to_string()],
        }
    }

    fn at(start: Instant, seconds: u64) -> Moment {
        Moment {
            at: start + Duration::from_secs(seconds),
            wall: 0.0,
        }
    }

    fn shown(board: &UseBoard) -> Vec<(String, bool)> {
        board
            .apps()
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
        assert_eq!(board.recent()[0]["name"], "Zen");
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

    #[test]
    fn what_each_app_uses_is_listed_only_under_the_key_asked_for() {
        let mut board = UseBoard::default();
        board.update(&[using("Zen")], Moment::now());
        assert_eq!(
            board.apps_with_uses("cameras")[0]["cameras"],
            json!(["acpi:b"])
        );
        assert!(board.apps()[0].get("cameras").is_none());
    }
}
