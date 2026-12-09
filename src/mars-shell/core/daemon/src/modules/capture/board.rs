use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::session::{SessionId, Share};
use super::viewer::{Viewer, Watching};

const HOLD: Duration = Duration::from_secs(3);
const PICTURE_LONGEST: Duration = Duration::from_millis(1500);
const RECENT_FOR: Duration = Duration::from_mins(10);
const RECENT_MOST: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryId {
    Named(SessionId),
    Unnamed(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
    Direct,
    Portal,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Moment {
    pub at: Instant,
    pub wall: f64,
}

#[derive(Debug)]
struct Entry {
    id: EntryId,
    viewer: Viewer,
    share: Share,
    route: Route,
    started: Moment,
    ended: Option<Moment>,
}

impl Entry {
    fn picture(&self) -> bool {
        matches!(self.id, EntryId::Named(_))
            && self
                .ended
                .is_some_and(|ended| ended.at.duration_since(self.started.at) < PICTURE_LONGEST)
    }
}

#[derive(Debug)]
struct Recent {
    viewer: Viewer,
    ended: Moment,
    picture: bool,
}

#[derive(Debug, Default)]
pub(super) struct Board {
    entries: Vec<Entry>,
    recent: Vec<Recent>,
    next_unnamed: u64,
}

impl Board {
    pub(super) fn start(&mut self, id: EntryId, share: &Share, watching: Watching, now: Moment) {
        let route = watching.route;
        for viewer in self.not_yet_credited(watching) {
            self.entries.push(Entry {
                id,
                viewer,
                share: share.clone(),
                route,
                started: now,
                ended: None,
            });
        }
    }

    fn not_yet_credited(&self, watching: Watching) -> Vec<Viewer> {
        if watching.route == Route::Direct {
            return watching.viewers;
        }
        let credited = |viewer: &Viewer| {
            self.entries.iter().any(|entry| {
                entry.route == Route::Portal && entry.ended.is_none() && entry.viewer == *viewer
            })
        };
        let fresh: Vec<Viewer> = watching
            .viewers
            .iter()
            .filter(|viewer| !credited(viewer))
            .cloned()
            .collect();
        if fresh.is_empty() {
            watching.viewers
        } else {
            fresh
        }
    }

    pub(super) fn start_unnamed(&mut self, share: &Share, now: Moment) {
        self.next_unnamed += 1;
        let id = EntryId::Unnamed(self.next_unnamed);
        let watching = Watching {
            route: Route::Direct,
            viewers: vec![Viewer::unknown()],
        };
        self.start(id, share, watching, now);
    }

    pub(super) fn knows(&self, id: SessionId) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.id == EntryId::Named(id) && entry.ended.is_none())
    }

    pub(super) fn end(&mut self, id: SessionId, now: Moment) {
        for entry in self.live_mut() {
            if entry.id == EntryId::Named(id) {
                entry.ended = Some(now);
            }
        }
    }

    pub(super) fn end_named_except(&mut self, still_live: &[SessionId], now: Moment) {
        for entry in self.live_mut() {
            if let EntryId::Named(id) = entry.id
                && !still_live.contains(&id)
            {
                entry.ended = Some(now);
            }
        }
    }

    pub(super) fn end_unnamed(&mut self, share: &Share, now: Moment) {
        let oldest = self
            .live_mut()
            .filter(|entry| matches!(entry.id, EntryId::Unnamed(_)) && entry.share == *share)
            .min_by_key(|entry| entry.started.at);
        if let Some(entry) = oldest {
            entry.ended = Some(now);
        }
    }

    pub(super) fn drop_unnamed(&mut self) {
        self.entries
            .retain(|entry| !matches!(entry.id, EntryId::Unnamed(_)));
    }

    pub(super) fn unname_live(&mut self) {
        let mut next = self.next_unnamed;
        for entry in self
            .entries
            .iter_mut()
            .filter(|entry| entry.ended.is_none())
        {
            if matches!(entry.id, EntryId::Named(_)) {
                next += 1;
                entry.id = EntryId::Unnamed(next);
            }
        }
        self.next_unnamed = next;
    }

    pub(super) fn live_sessions_of(&self, key: &str) -> Vec<SessionId> {
        let mut ids: Vec<SessionId> = Vec::new();
        for entry in &self.entries {
            if let (EntryId::Named(id), None) = (entry.id, entry.ended)
                && entry.viewer.key == key
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
        ids
    }

    pub(super) fn expire(&mut self, now: Instant) {
        let (gone, kept): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| entry.ended.is_some_and(|ended| now >= ended.at + HOLD));
        self.entries = kept;
        for entry in gone {
            self.remember(&entry);
        }
        self.recent
            .retain(|recent| now < recent.ended.at + RECENT_FOR);
    }

    fn remember(&mut self, entry: &Entry) {
        let Some(ended) = entry.ended else {
            return;
        };
        let still_shown = self
            .entries
            .iter()
            .any(|other| other.viewer.key == entry.viewer.key);
        if still_shown {
            return;
        }
        let picture = entry.picture();
        self.recent
            .retain(|recent| recent.viewer.key != entry.viewer.key);
        self.recent.insert(
            0,
            Recent {
                viewer: entry.viewer.clone(),
                ended,
                picture,
            },
        );
        self.recent.truncate(RECENT_MOST);
    }

    #[must_use]
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        let holds = self
            .entries
            .iter()
            .filter_map(|entry| entry.ended.map(|ended| ended.at + HOLD));
        let recents = self
            .recent
            .iter()
            .map(|recent| recent.ended.at + RECENT_FOR);
        holds.chain(recents).min()
    }

    #[must_use]
    pub(super) fn view(&self, named: bool) -> Value {
        let mut firsts: Vec<&Viewer> = Vec::new();
        for entry in &self.entries {
            if !firsts.iter().any(|viewer| viewer.key == entry.viewer.key) {
                firsts.push(&entry.viewer);
            }
        }
        let apps: Vec<Value> = firsts
            .into_iter()
            .map(|viewer| self.app_view(viewer))
            .collect();
        let recent: Vec<Value> = self
            .recent
            .iter()
            .map(|recent| {
                json!({
                    "key": recent.viewer.key, "name": recent.viewer.name,
                    "icon": recent.viewer.icon, "at": recent.ended.wall,
                    "picture": recent.picture,
                })
            })
            .collect();
        json!({"apps": apps, "recent": recent, "named": named})
    }

    fn app_view(&self, viewer: &Viewer) -> Value {
        let key = viewer.key.as_str();
        let entries: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| entry.viewer.key == key)
            .collect();
        let live = entries.iter().any(|entry| entry.ended.is_none());
        let mut shares: Vec<Value> = Vec::new();
        for entry in entries
            .iter()
            .filter(|entry| entry.ended.is_none() || !live)
        {
            let share = json!({"kind": entry.share.kind.as_str(), "target": entry.share.target});
            if !shares.contains(&share) {
                shares.push(share);
            }
        }
        let since = entries
            .iter()
            .map(|entry| entry.started.wall)
            .fold(f64::INFINITY, f64::min);
        json!({
            "key": key, "name": viewer.name, "icon": viewer.icon,
            "shares": shares, "since": since, "live": live,
            "picture": !live && entries.iter().all(|entry| entry.picture()),
            "portal": entries.iter().any(|entry| entry.route == Route::Portal),
            "stoppable": !self.live_sessions_of(key).is_empty(),
        })
    }

    fn live_mut(&mut self) -> impl Iterator<Item = &mut Entry> {
        self.entries
            .iter_mut()
            .filter(|entry| entry.ended.is_none())
    }
}
