use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::Path;

use super::super::look;
use super::{CURSORS, INDEX};
use crate::util::inotify::{Event, Happened, Inotify, Watch, dir_changes};

enum Changes {
    Root,
    Entry(OsString),
    Theme,
    Cursors,
}

pub(super) fn candidate(key: &str) -> bool {
    !key.starts_with('.')
        && key != "default"
        && !look::generated_name(key)
        && !key.chars().any(char::is_control)
}

pub(in crate::modules::pointer) struct Watches {
    notify: Inotify,
    interests: HashMap<i32, Vec<Changes>>,
}

impl Watches {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            notify: Inotify::new()?,
            interests: HashMap::new(),
        })
    }

    fn listen(&mut self, path: &Path, changes: Changes) -> bool {
        let flags = dir_changes() | Watch::DELETE_SELF | Watch::MOVE_SELF;
        let Ok(wd) = self.notify.add(path, flags) else {
            return false;
        };
        self.interests.entry(wd).or_default().push(changes);
        true
    }

    pub(super) fn root(&mut self, path: &Path) {
        if self.listen(path, Changes::Root) {
            return;
        }
        let mut missing = path;
        while let (Some(parent), Some(key)) = (missing.parent(), missing.file_name()) {
            if self.listen(parent, Changes::Entry(key.to_owned())) {
                break;
            }
            missing = parent;
        }
    }

    pub(super) fn theme(&mut self, path: &Path) {
        self.listen(path, Changes::Theme);
    }

    pub(super) fn cursors(&mut self, path: &Path) {
        self.listen(path, Changes::Cursors);
    }

    pub(in crate::modules::pointer) async fn changed(&self) -> io::Result<()> {
        loop {
            let events = self.notify.events().await?;
            if events.iter().any(|event| self.relevant(event)) {
                return Ok(());
            }
        }
    }

    fn relevant(&self, event: &Event) -> bool {
        if event
            .flags
            .intersects(Happened::DELETE_SELF | Happened::MOVE_SELF | Happened::IGNORED)
            || event.wd < 0
        {
            return true;
        }
        let Some(interests) = self.interests.get(&event.wd) else {
            return false;
        };
        interests.iter().any(|change| match change {
            Changes::Root => event.name_text().is_some_and(candidate),
            Changes::Entry(key) => event.name.as_ref() == Some(key),
            Changes::Theme => matches!(event.name_text(), Some(CURSORS | INDEX)),
            Changes::Cursors => true,
        })
    }
}
