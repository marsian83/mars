use std::io;
use std::path::{Path, PathBuf};

use crate::util::inotify::{self, Event, Happened, Inotify, Watch};

pub struct StateFileWatch {
    inotify: Inotify,
    folder: PathBuf,
    file: &'static str,
    nearest: Option<Nearest>,
    folder_watch: Option<i32>,
}

struct Nearest {
    watch: i32,
    path: PathBuf,
    next: Option<String>,
}

fn comes_or_goes() -> Watch {
    Watch::CREATE
        | Watch::DELETE
        | Watch::MOVED_TO
        | Watch::MOVED_FROM
        | Watch::DELETE_SELF
        | Watch::MOVE_SELF
}

fn went_itself() -> Happened {
    Happened::DELETE_SELF | Happened::MOVE_SELF | Happened::IGNORED
}

impl StateFileWatch {
    pub fn new(folder: PathBuf, file: &'static str) -> io::Result<StateFileWatch> {
        let mut watch = StateFileWatch {
            inotify: Inotify::new()?,
            folder,
            file,
            nearest: None,
            folder_watch: None,
        };
        watch.rewatch();
        Ok(watch)
    }

    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.folder.join(self.file)
    }

    fn rewatch(&mut self) {
        self.watch_nearest();
        while self.deeper_came_meanwhile() {
            self.watch_nearest();
        }
        if let Some(stale) = self.folder_watch.take() {
            self.inotify.remove(stale);
        }
        self.folder_watch = self.inotify.add(&self.folder, inotify::dir_changes()).ok();
    }

    fn watch_nearest(&mut self) {
        if let Some(stale) = self.nearest.take() {
            self.inotify.remove(stale.watch);
        }
        self.nearest = self.folder.ancestors().skip(1).find_map(|ancestor| {
            Some(Nearest {
                watch: self.inotify.add(ancestor, comes_or_goes()).ok()?,
                path: ancestor.to_path_buf(),
                next: next_below(&self.folder, ancestor),
            })
        });
    }

    fn deeper_came_meanwhile(&self) -> bool {
        let Some(nearest) = &self.nearest else {
            return false;
        };
        let Some(next) = &nearest.next else {
            return false;
        };
        let deeper = nearest.path.join(next);
        deeper != self.folder && deeper.is_dir()
    }

    fn moved_on_the_way(&self, event: &Event) -> bool {
        let Some(nearest) = &self.nearest else {
            return false;
        };
        event.wd == nearest.watch
            && (event.flags.intersects(went_itself())
                || event.name_text() == nearest.next.as_deref())
    }

    pub async fn changed(&mut self) -> io::Result<()> {
        loop {
            let events = self.inotify.events().await?;
            let way_changed = events.iter().any(|event| self.moved_on_the_way(event));
            let file_changed = events.iter().any(|event| {
                Some(event.wd) == self.folder_watch && event.name_text() == Some(self.file)
            });
            if way_changed {
                self.rewatch();
            }
            if way_changed || file_changed {
                return Ok(());
            }
        }
    }
}

fn next_below(folder: &Path, ancestor: &Path) -> Option<String> {
    let below = folder.strip_prefix(ancestor).ok()?;
    let next = below.components().next()?;
    Some(next.as_os_str().to_string_lossy().into_owned())
}
