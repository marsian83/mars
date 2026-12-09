use std::io;
use std::path::PathBuf;

use crate::util::inotify::{self, Inotify, Watch};

pub(crate) struct StateFileWatch {
    inotify: Inotify,
    folder: PathBuf,
    file: &'static str,
    parent_watch: Option<i32>,
    folder_watch: Option<i32>,
}

fn comes_or_goes() -> Watch {
    Watch::CREATE | Watch::DELETE | Watch::MOVED_TO | Watch::MOVED_FROM
}

impl StateFileWatch {
    pub(crate) fn new(folder: PathBuf, file: &'static str) -> io::Result<StateFileWatch> {
        let inotify = Inotify::new()?;
        let parent_watch = folder
            .parent()
            .and_then(|parent| inotify.add(parent, comes_or_goes()).ok());
        let mut watch = StateFileWatch {
            inotify,
            folder,
            file,
            parent_watch,
            folder_watch: None,
        };
        watch.rewatch_folder();
        Ok(watch)
    }

    #[must_use]
    pub(crate) fn path(&self) -> PathBuf {
        self.folder.join(self.file)
    }

    fn rewatch_folder(&mut self) {
        if let Some(stale) = self.folder_watch.take() {
            self.inotify.remove(stale);
        }
        self.folder_watch = self.inotify.add(&self.folder, inotify::dir_changes()).ok();
    }

    pub(crate) async fn changed(&mut self) -> io::Result<()> {
        let folder_name = self
            .folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        loop {
            let events = self.inotify.events().await?;
            let folder_came_or_went = events.iter().any(|event| {
                Some(event.wd) == self.parent_watch && event.name_text() == folder_name.as_deref()
            });
            let file_changed = events.iter().any(|event| {
                Some(event.wd) == self.folder_watch && event.name_text() == Some(self.file)
            });
            if folder_came_or_went {
                self.rewatch_folder();
            }
            if folder_came_or_went || file_changed {
                return Ok(());
            }
        }
    }
}
