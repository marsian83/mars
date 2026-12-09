use std::path::Path;
use std::time::Duration;

use rustix::fs::inotify::WatchFlags;
use tokio::time::Instant;

use super::model::Paths;
use crate::util::inotify;
use crate::util::inotify::Event;
use crate::util::inotify::Inotify;

const REWATCH: Duration = Duration::from_secs(30);

const STATE_FILES: [&str; 2] = ["vpn.json", "vpn-places.json"];

pub(super) struct Watches {
    pub(super) inotify: Inotify,
    pub(super) state_dir: Option<i32>,
    pub(super) index_dir: Option<i32>,
    pub(super) run_dir: Option<i32>,
    pub(super) killswitch_dir: Option<i32>,
}

impl Watches {
    pub(super) fn new(paths: &Paths) -> anyhow::Result<Watches> {
        let mut watches = Watches {
            inotify: Inotify::new()?,
            state_dir: None,
            index_dir: None,
            run_dir: None,
            killswitch_dir: None,
        };
        watches.add_missing(paths);
        Ok(watches)
    }

    pub(super) fn add_missing(&mut self, paths: &Paths) {
        let inotify = &self.inotify;
        let add = |dir: Option<&Path>, mask: WatchFlags| inotify.add(dir?, mask).ok();
        let killswitch_dir = paths.ks_mark.parent();
        if self.state_dir.is_none() {
            self.state_dir = add(Some(&paths.state_dir), inotify::dir_changes());
        }
        if self.index_dir.is_none() {
            self.index_dir = add(paths.index.parent(), inotify::dir_changes());
        }
        if self.run_dir.is_none() {
            let comes_or_goes = WatchFlags::CREATE
                | WatchFlags::DELETE
                | WatchFlags::MOVED_TO
                | WatchFlags::MOVED_FROM;
            self.run_dir = add(killswitch_dir.and_then(Path::parent), comes_or_goes);
        }
        if self.killswitch_dir.is_none() {
            self.killswitch_dir = add(
                killswitch_dir,
                inotify::dir_changes() | WatchFlags::DELETE_SELF,
            );
        }
    }

    pub(super) fn any_missing(&self) -> bool {
        self.state_dir.is_none() || self.index_dir.is_none() || self.killswitch_dir.is_none()
    }

    pub(super) fn next_rewatch(&self) -> Option<Instant> {
        self.any_missing().then(|| Instant::now() + REWATCH)
    }

    pub(super) fn rewatch(&mut self, paths: &Paths) -> Option<Instant> {
        self.add_missing(paths);
        self.next_rewatch()
    }

    pub(super) fn touch_read_files(&mut self, events: &[Event], paths: &Paths) -> bool {
        let file_name = |path: Option<&Path>| {
            path.and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
        };
        let index_name = file_name(Some(&paths.index));
        let killswitch_dir_name = file_name(paths.ks_mark.parent());
        let mut touched = false;
        for event in events {
            let name = event.name_text();
            if Some(event.wd) == self.state_dir {
                touched |= name.is_some_and(|n| STATE_FILES.contains(&n));
            } else if Some(event.wd) == self.index_dir {
                touched |= name == index_name.as_deref();
            } else if Some(event.wd) == self.run_dir {
                if name == killswitch_dir_name.as_deref() {
                    if let Some(wd) = self.killswitch_dir.take() {
                        self.inotify.remove(wd);
                    }
                    touched = true;
                }
            } else if Some(event.wd) == self.killswitch_dir {
                touched = true;
            }
        }
        if touched {
            self.add_missing(paths);
        }
        touched
    }
}
