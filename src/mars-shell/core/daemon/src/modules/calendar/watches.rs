use std::path::Path;

use super::paths::TIMERS_FILE;
use super::paths::cache_dir;
use super::paths::config_path;
use super::paths::timers_path;
use crate::util::inotify;
use crate::util::inotify::Inotify;

fn watch_dir(inotify: &Inotify, dir: &Path) -> Option<i32> {
    inotify.add(dir, inotify::dir_changes()).ok()
}

fn watch_parent(inotify: &Inotify, path: &Path) -> Option<i32> {
    watch_dir(inotify, path.parent()?)
}

#[derive(Clone, Copy)]
pub(super) enum Change {
    Calendars,
    Timers,
}

pub(super) struct Watches {
    config: Option<i32>,
    cache: Option<i32>,
    timers: Option<i32>,
}

impl Watches {
    pub(super) fn new(inotify: &Inotify) -> Watches {
        Watches {
            config: watch_parent(inotify, &config_path()),
            cache: watch_dir(inotify, &cache_dir()),
            timers: watch_parent(inotify, &timers_path()),
        }
    }

    pub(super) fn any_missing(&self) -> bool {
        self.config.is_none() || self.cache.is_none() || self.timers.is_none()
    }

    pub(super) fn add_missing(&mut self, inotify: &Inotify) -> Option<Change> {
        if self.config.is_none() {
            self.config = watch_parent(inotify, &config_path());
        }
        if self.timers.is_none() {
            self.timers = watch_parent(inotify, &timers_path());
        }
        if self.cache.is_some() {
            return None;
        }
        self.cache = watch_dir(inotify, &cache_dir());
        self.cache.map(|_| Change::Calendars)
    }

    pub(super) fn change(&self, changed: &[inotify::Event]) -> Option<Change> {
        let watched = |watch: Option<i32>, event: &inotify::Event| Some(event.wd) == watch;
        if changed
            .iter()
            .any(|event| watched(self.config, event) || watched(self.cache, event))
        {
            return Some(Change::Calendars);
        }
        changed
            .iter()
            .any(|event| watched(self.timers, event) && event.name_text() == Some(TIMERS_FILE))
            .then_some(Change::Timers)
    }
}
