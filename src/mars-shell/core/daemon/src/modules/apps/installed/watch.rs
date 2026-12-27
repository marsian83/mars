use std::future;
use std::io;
use std::time::Duration;

use crate::util::desktop::{self, LauncherFolders};
use crate::util::inotify::Inotify;
use crate::util::installed_package;
use crate::util::state_file_watch::StateFileWatch;
use crate::util::system_root;

const PACMAN_LOCK: &str = "db.lck";
pub(super) const QUIET: Duration = Duration::from_millis(150);

pub(super) struct InstallsWatch {
    launchers: Option<LauncherWatch>,
    pacman_lock: Option<StateFileWatch>,
}

struct LauncherWatch {
    inotify: Inotify,
    folders: LauncherFolders,
}

impl InstallsWatch {
    pub(super) fn start() -> InstallsWatch {
        desktop::forget_installed_apps();
        let pacman_db = installed_package::pacman_database(&system_root());
        InstallsWatch {
            launchers: LauncherWatch::start()
                .inspect_err(|error| log::warn!("apps: watching the launchers: {error}"))
                .ok(),
            pacman_lock: StateFileWatch::new(pacman_db, PACMAN_LOCK)
                .inspect_err(|error| log::warn!("apps: watching pacman's lock: {error}"))
                .ok(),
        }
    }

    pub(super) async fn changed(&mut self) {
        loop {
            tokio::select! {
                changed = launchers_changed(self.launchers.as_mut()) => {
                    if let Err(error) = changed {
                        log::warn!("apps: watching the launchers: {error}");
                        self.launchers = None;
                    }
                }
                changed = lock_changed(self.pacman_lock.as_mut()) => {
                    if let Err(error) = changed {
                        log::warn!("apps: watching pacman's lock: {error}");
                        self.pacman_lock = None;
                    }
                }
            }
            if !self.pacman_runs() {
                desktop::forget_installed_apps();
                return;
            }
        }
    }

    pub(super) fn pacman_runs(&self) -> bool {
        self.pacman_lock
            .as_ref()
            .is_some_and(|lock| lock.path().exists())
    }
}

impl LauncherWatch {
    fn start() -> io::Result<LauncherWatch> {
        let inotify = Inotify::new()?;
        let folders = LauncherFolders::watch(&inotify, &desktop::data_dirs());
        Ok(LauncherWatch { inotify, folders })
    }

    async fn changed(&mut self) -> io::Result<()> {
        loop {
            let events = self.inotify.events().await?;
            let news = self.folders.news(&events);
            if news.folders {
                *self = LauncherWatch::start()?;
            }
            if news.launchers {
                return Ok(());
            }
        }
    }
}

async fn launchers_changed(watch: Option<&mut LauncherWatch>) -> io::Result<()> {
    match watch {
        Some(watch) => watch.changed().await,
        None => future::pending().await,
    }
}

async fn lock_changed(watch: Option<&mut StateFileWatch>) -> io::Result<()> {
    match watch {
        Some(watch) => watch.changed().await,
        None => future::pending().await,
    }
}
