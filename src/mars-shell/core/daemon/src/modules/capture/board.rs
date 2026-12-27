use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::session::{SessionId, Share};
use super::viewer::Watching;
use crate::util::browser_sites::{Browser, BrowserSites};
use crate::util::viewers::{HOLD, Moment, RecentViewers, Took, Viewer};

const PICTURE_LONGEST: Duration = Duration::from_millis(1500);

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

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Stops {
    pub sessions: Vec<SessionId>,
    pub tabs: Vec<(Browser, String)>,
}

impl Stops {
    fn any(&self) -> bool {
        !self.sessions.is_empty() || !self.tabs.is_empty()
    }
}

#[derive(Debug)]
struct Entry {
    id: EntryId,
    asker: Viewer,
    viewer: Viewer,
    share: Share,
    route: Route,
    started: Moment,
    share_started: Moment,
    ended: Option<Moment>,
}

impl Entry {
    fn picture(&self) -> bool {
        matches!(self.id, EntryId::Named(_))
            && self.ended.is_some_and(|ended| {
                ended.at.duration_since(self.share_started.at) < PICTURE_LONGEST
            })
    }
}

#[derive(Debug, Default)]
pub(super) struct Board {
    entries: Vec<Entry>,
    recent: RecentViewers,
    next_unnamed: u64,
}

impl Board {
    pub(super) fn start(&mut self, id: EntryId, share: &Share, watching: Watching, now: Moment) {
        let route = watching.route;
        for viewer in self.not_yet_credited(watching) {
            self.entries.push(Entry {
                id,
                asker: viewer.clone(),
                viewer,
                share: share.clone(),
                route,
                started: now,
                share_started: now,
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
                entry.route == Route::Portal && entry.ended.is_none() && entry.asker == *viewer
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

    pub(super) fn live_askers(&self) -> impl Iterator<Item = &Viewer> {
        self.entries
            .iter()
            .filter(|entry| entry.ended.is_none())
            .map(|entry| &entry.asker)
    }

    pub(super) fn name_sites(&mut self, sites: &mut BrowserSites, now: Moment) {
        let mut askers: Vec<(EntryId, Viewer)> = Vec::new();
        for entry in self.live_mut() {
            let asked = (entry.id, entry.asker.clone());
            if entry.asker.browser.is_some() && !askers.contains(&asked) {
                askers.push(asked);
            }
        }
        for (id, asker) in askers {
            let named = sites.named_viewers(std::slice::from_ref(&asker));
            self.rename(id, &asker, &named, now);
        }
    }

    pub(super) fn rename(&mut self, id: EntryId, asker: &Viewer, named: &[Viewer], now: Moment) {
        let is_its = |entry: &Entry| entry.id == id && entry.asker == *asker;
        let Some(first) = self.entries.iter().find(|entry| is_its(entry)) else {
            return;
        };
        let (share, route, share_started) = (first.share.clone(), first.route, first.share_started);
        let mut fresh: Vec<&Viewer> = Vec::new();
        for viewer in named {
            let shown = self
                .live_mut()
                .any(|entry| is_its(entry) && entry.viewer.key == viewer.key);
            if !shown {
                fresh.push(viewer);
            }
        }
        for entry in self.live_mut().filter(|entry| is_its(entry)) {
            if let Some(viewer) = named.iter().find(|viewer| viewer.key == entry.viewer.key) {
                entry.viewer.clone_from(viewer);
                continue;
            }
            match fresh.pop() {
                Some(viewer) if entry.viewer.site.is_none() => entry.viewer.clone_from(viewer),
                Some(viewer) => {
                    fresh.push(viewer);
                    entry.ended = Some(now);
                }
                None => entry.ended = Some(now),
            }
        }
        for viewer in fresh {
            self.entries.push(Entry {
                id,
                asker: asker.clone(),
                viewer: viewer.clone(),
                share: share.clone(),
                route,
                started: now,
                share_started,
                ended: None,
            });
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
            .min_by_key(|entry| entry.started.at)
            .map(|entry| entry.id);
        for entry in self.live_mut().filter(|entry| Some(entry.id) == oldest) {
            entry.ended = Some(now);
        }
    }

    pub(super) fn drop_unnamed(&mut self) {
        self.entries
            .retain(|entry| !matches!(entry.id, EntryId::Unnamed(_)));
    }

    pub(super) fn unname_live(&mut self) {
        let mut renamed: Vec<(SessionId, u64)> = Vec::new();
        let mut next = self.next_unnamed;
        for entry in self
            .entries
            .iter_mut()
            .filter(|entry| entry.ended.is_none())
        {
            let EntryId::Named(session) = entry.id else {
                continue;
            };
            let unnamed =
                if let Some((_, unnamed)) = renamed.iter().find(|(was, _)| *was == session) {
                    *unnamed
                } else {
                    next += 1;
                    renamed.push((session, next));
                    next
                };
            entry.id = EntryId::Unnamed(unnamed);
        }
        self.next_unnamed = next;
    }

    pub(super) fn stops_of(&self, key: &str) -> Stops {
        let live = || self.entries.iter().filter(|entry| entry.ended.is_none());
        let mut stops = Stops::default();
        for entry in live().filter(|entry| entry.viewer.key == key) {
            let EntryId::Named(id) = entry.id else {
                continue;
            };
            let shared = live().any(|other| {
                other.id == entry.id && other.asker == entry.asker && other.viewer.key != key
            });
            if !shared {
                if !stops.sessions.contains(&id) {
                    stops.sessions.push(id);
                }
                continue;
            }
            let (Some(browser), Some(site)) = (&entry.viewer.browser, &entry.viewer.site) else {
                continue;
            };
            for tab in &site.tabs {
                let stop = (browser.clone(), tab.clone());
                if !stops.tabs.contains(&stop) {
                    stops.tabs.push(stop);
                }
            }
        }
        stops
    }

    pub(super) fn expire(&mut self, now: Instant) {
        let (gone, kept): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| entry.ended.is_some_and(|ended| now >= ended.at + HOLD));
        self.entries = kept;
        for entry in gone {
            self.remember(&entry);
        }
        self.recent.expire(now);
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
        let took = if entry.picture() {
            Took::Picture
        } else {
            Took::Longer
        };
        self.recent.remember(&entry.viewer, ended, took);
    }

    #[must_use]
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        let holds = self
            .entries
            .iter()
            .filter_map(|entry| entry.ended.map(|ended| ended.at + HOLD));
        holds.chain(self.recent.next_deadline()).min()
    }

    #[must_use]
    pub(super) fn view(&self, named: bool, looked: bool) -> Value {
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
        json!({"apps": apps, "recent": self.recent.view(), "named": named, "looked": looked})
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
        let mut app = viewer.to_json();
        app["shares"] = json!(shares);
        app["since"] = json!(since);
        app["live"] = json!(live);
        app["picture"] = json!(!live && entries.iter().all(|entry| entry.picture()));
        app["portal"] = json!(entries.iter().any(|entry| entry.route == Route::Portal));
        app["stoppable"] = json!(self.stops_of(key).any());
        app
    }

    fn live_mut(&mut self) -> impl Iterator<Item = &mut Entry> {
        self.entries
            .iter_mut()
            .filter(|entry| entry.ended.is_none())
    }
}
