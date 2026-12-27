use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::places::Places;
use crate::hub::{Follower, Hub};
use crate::util::desktop::INSTALLED_APPS_TOPIC;
use crate::util::inotify::{self, Event, Happened, Inotify};

const AUTOSTART: &str = "autostart";
pub(super) const QUIET: Duration = Duration::from_millis(150);

pub(super) struct EntriesWatch {
    inotify: Inotify,
    installed_apps: Follower,
    folders: Vec<PathBuf>,
    folder_watches: Vec<i32>,
    parent_watches: Vec<i32>,
}

impl EntriesWatch {
    pub(super) fn start(places: &Places, hub: &Hub) -> io::Result<EntriesWatch> {
        let mut watch = EntriesWatch {
            inotify: Inotify::new()?,
            installed_apps: hub.follow(&[INSTALLED_APPS_TOPIC]),
            folders: autostart_folders(places),
            folder_watches: Vec::new(),
            parent_watches: Vec::new(),
        };
        watch.rewatch();
        Ok(watch)
    }

    pub(super) fn follow(&mut self, places: &Places) -> bool {
        let folders = autostart_folders(places);
        if folders == self.folders {
            return false;
        }
        self.folders = folders;
        self.rewatch();
        true
    }

    fn rewatch(&mut self) {
        for stale in self
            .folder_watches
            .drain(..)
            .chain(self.parent_watches.drain(..))
        {
            self.inotify.remove(stale);
        }
        for folder in &self.folders {
            if let Some(wd) = watched(&self.inotify, folder) {
                self.folder_watches.push(wd);
            }
            if let Some(wd) = folder
                .parent()
                .and_then(|parent| watched(&self.inotify, parent))
            {
                self.parent_watches.push(wd);
            }
        }
    }

    pub(super) async fn changed(&mut self) -> io::Result<()> {
        loop {
            let events = tokio::select! {
                events = self.inotify.events() => events?,
                _ = self.installed_apps.changed_topics() => return Ok(()),
            };
            let change = Change::of(&events, &self.folder_watches, &self.parent_watches);
            if change.folders {
                self.rewatch();
            }
            if change.entries || change.folders {
                return Ok(());
            }
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Change {
    pub entries: bool,
    pub folders: bool,
}

impl Change {
    #[must_use]
    pub(super) fn of(events: &[Event], folder_watches: &[i32], parent_watches: &[i32]) -> Change {
        if events
            .iter()
            .any(|event| event.flags.contains(Happened::QUEUE_OVERFLOW))
        {
            return Change {
                entries: true,
                folders: true,
            };
        }
        let folders = events.iter().any(|event| {
            parent_watches.contains(&event.wd)
                && event.flags.contains(Happened::ISDIR)
                && event.name_text() == Some(AUTOSTART)
        });
        let entries = events.iter().any(|event| {
            folder_watches.contains(&event.wd)
                && event.name_text().is_some_and(|name| !name.starts_with('.'))
        });
        Change { entries, folders }
    }
}

fn autostart_folders(places: &Places) -> Vec<PathBuf> {
    let mut folders = vec![places.user.clone()];
    folders.extend(places.system.iter().cloned());
    folders
}

fn watched(inotify: &Inotify, folder: &Path) -> Option<i32> {
    match inotify.add(folder, inotify::dir_changes()) {
        Ok(wd) => Some(wd),
        Err(error) => {
            log::debug!("startup: watching {}: {error}", folder.display());
            None
        }
    }
}
