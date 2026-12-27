use std::io;
use std::path::Path;
use std::time::Duration;

use tokio::time::Instant;

use super::search_path::SearchPath;
use crate::util::desktop::{self, LauncherFolders, LauncherNews};
use crate::util::inotify::{self, Event, Happened, Inotify};

const LIST_ENDINGS: [&str; 2] = ["mimeapps.list", "xdg-terminals.list"];
pub(super) const QUIET: Duration = Duration::from_millis(150);
pub(super) const LONGEST_WAIT: Duration = Duration::from_secs(1);

pub(super) struct DefaultsWatch {
    inotify: Inotify,
    config_watch: Option<i32>,
    app_watches: LauncherFolders,
}

impl DefaultsWatch {
    pub(super) fn start() -> io::Result<DefaultsWatch> {
        let mut watch = DefaultsWatch {
            inotify: Inotify::new()?,
            config_watch: None,
            app_watches: LauncherFolders::default(),
        };
        watch.rewatch();
        Ok(watch)
    }

    fn rewatch(&mut self) {
        for stale in self
            .config_watch
            .take()
            .into_iter()
            .chain(self.app_watches.take_watches())
        {
            self.inotify.remove(stale);
        }
        let search = SearchPath::from_env();
        self.config_watch = self.watched(&search.config_home);
        self.app_watches = LauncherFolders::watch(&self.inotify, &search.data_dirs);
    }

    fn watched(&self, folder: &Path) -> Option<i32> {
        match self.inotify.add(folder, inotify::dir_changes()) {
            Ok(wd) => Some(wd),
            Err(error) => {
                log::debug!("handlers: watching {}: {error}", folder.display());
                None
            }
        }
    }

    pub(super) async fn changed(&mut self) -> io::Result<()> {
        loop {
            let events = self.inotify.events().await?;
            let changes = Changes::of(&events, self.config_watch, &self.app_watches);
            if changes.apps {
                desktop::forget_installed_apps();
            }
            if changes.folders {
                self.rewatch();
            }
            if changes.apps || changes.lists {
                return Ok(());
            }
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Changes {
    pub apps: bool,
    pub folders: bool,
    pub lists: bool,
}

impl Changes {
    #[must_use]
    pub(super) fn of(
        events: &[Event],
        config_watch: Option<i32>,
        app_watches: &LauncherFolders,
    ) -> Changes {
        if events
            .iter()
            .any(|event| event.flags.contains(Happened::QUEUE_OVERFLOW))
        {
            return Changes {
                apps: true,
                folders: true,
                lists: true,
            };
        }
        let LauncherNews { launchers, folders } = app_watches.news(events);
        let lists = events.iter().any(|event| {
            (Some(event.wd) == config_watch || app_watches.contains(event.wd))
                && !event.flags.contains(Happened::ISDIR)
                && is_a_list(event)
        });
        Changes {
            apps: launchers,
            folders,
            lists,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Settling {
    first: Option<Instant>,
    last: Option<Instant>,
    at_once: bool,
}

impl Settling {
    pub(super) fn at_once(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.at_once = true;
    }

    pub(super) fn changed(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    #[must_use]
    pub(super) fn due(&self) -> Option<Instant> {
        let first = self.first?;
        if self.at_once {
            return Some(first);
        }
        let last = self.last.unwrap_or(first);
        Some((last + QUIET).min(first + LONGEST_WAIT))
    }
}

fn is_a_list(event: &Event) -> bool {
    event.name_text().is_some_and(|name| {
        !name.starts_with('.') && LIST_ENDINGS.iter().any(|ending| name.ends_with(ending))
    })
}
