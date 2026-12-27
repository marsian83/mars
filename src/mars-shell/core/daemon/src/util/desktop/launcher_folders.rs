use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::util::inotify::{self, Event, Happened, Inotify};

const APPLICATIONS: &str = "applications";
const ENTRY_ENDING: &str = ".desktop";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LauncherNews {
    pub launchers: bool,
    pub folders: bool,
}

#[derive(Debug, Default)]
pub struct LauncherFolders {
    watched: Vec<i32>,
    awaited: Vec<(i32, OsString)>,
}

impl LauncherFolders {
    #[must_use]
    pub fn watch(inotify: &Inotify, data_dirs: &[PathBuf]) -> LauncherFolders {
        let added = |folder: &Path| {
            inotify
                .add(folder, inotify::dir_changes())
                .inspect_err(|error| log::debug!("watching {}: {error}", folder.display()))
                .ok()
        };
        let mut watched = Vec::new();
        let mut awaited = Vec::new();
        for dir in data_dirs {
            let applications = dir.join(APPLICATIONS);
            let mut nearest = None;
            while let Some((parent, name)) =
                first_missing(&applications).filter(|missing| nearest.as_ref() != Some(missing))
            {
                awaited.extend(added(parent).map(|wd| (wd, name.clone())));
                nearest = Some((parent, name));
            }
            let mut there = Vec::new();
            folders_under(&applications, &mut there);
            watched.extend(there.iter().filter_map(|folder| added(folder)));
        }
        LauncherFolders {
            awaited,
            ..LauncherFolders::of_watches(watched)
        }
    }

    #[must_use]
    pub fn of_watches(watched: Vec<i32>) -> LauncherFolders {
        LauncherFolders {
            watched,
            awaited: Vec::new(),
        }
    }

    #[must_use]
    pub fn contains(&self, wd: i32) -> bool {
        self.watched.contains(&wd)
    }

    pub fn take_watches(&mut self) -> impl Iterator<Item = i32> {
        self.watched
            .drain(..)
            .chain(self.awaited.drain(..).map(|(wd, _)| wd))
    }

    #[must_use]
    pub fn news(&self, events: &[Event]) -> LauncherNews {
        let mut news = LauncherNews::default();
        for event in events {
            if event.flags.contains(Happened::QUEUE_OVERFLOW) || self.is_awaited(event) {
                return LauncherNews {
                    launchers: true,
                    folders: true,
                };
            }
            if !self.contains(event.wd) {
                continue;
            }
            let folder = event.flags.contains(Happened::ISDIR);
            news.folders |= folder;
            news.launchers |= folder
                || event
                    .name_text()
                    .is_some_and(|name| !name.starts_with('.') && name.ends_with(ENTRY_ENDING));
        }
        news
    }

    fn is_awaited(&self, event: &Event) -> bool {
        self.awaited
            .iter()
            .any(|(wd, name)| event.wd == *wd && event.name.as_ref() == Some(name))
    }
}

fn first_missing(folder: &Path) -> Option<(&Path, OsString)> {
    let missing = folder.ancestors().take_while(|folder| !folder.is_dir());
    missing.last().and_then(|missing| {
        let parent = missing.parent().filter(|parent| parent.is_dir())?;
        Some((parent, missing.file_name()?.to_os_string()))
    })
}

fn folders_under(folder: &Path, out: &mut Vec<PathBuf>) {
    let Ok(children) = fs::read_dir(folder) else {
        return;
    };
    out.push(folder.to_path_buf());
    for child in children.flatten() {
        if child.file_type().is_ok_and(|kind| kind.is_dir()) {
            folders_under(&child.path(), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    #[tokio::test]
    async fn a_launcher_folder_made_later_is_news_and_its_parents_other_files_are_not() {
        let home = env::temp_dir().join(format!("mars-launcher-folders-{}", process::id()));
        fs::create_dir_all(&home).unwrap();
        let data_dirs = [home.join("flatpak/share")];
        let inotify = Inotify::new().unwrap();
        let folders = LauncherFolders::watch(&inotify, &data_dirs);
        fs::create_dir(home.join("other")).unwrap();
        let events = inotify.events().await.unwrap();
        assert_eq!(folders.news(&events), LauncherNews::default());
        fs::create_dir_all(data_dirs[0].join(APPLICATIONS)).unwrap();
        let events = inotify.events().await.unwrap();
        assert!(folders.news(&events).folders);

        let folders = LauncherFolders::watch(&inotify, &data_dirs);
        fs::write(data_dirs[0].join("applications/pad.desktop"), "").unwrap();
        let events = inotify.events().await.unwrap();
        let news = folders.news(&events);
        assert!(news.launchers && !news.folders);
        fs::remove_dir_all(&home).unwrap();
    }
}
