use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::super::files::trash::{self, BatchRoom, MountTable, Trashed, Usable};
use super::progress::Totals;
use super::work::Work;

const WRITTEN_AHEAD_AT_MOST: Duration = Duration::from_secs(2);
const BLOCKS_BESIDE_ITS_BYTES: u64 = 3;
const INODES_PER_ITEM: u64 = 2;

pub(super) struct InfoAhead {
    pub at_most: Cell<Duration>,
    targets: RefCell<Vec<PathBuf>>,
    waiting: RefCell<HashMap<PathBuf, usize>>,
    written: RefCell<HashMap<PathBuf, trash::Recorded>>,
    rooms: RefCell<Vec<BatchRoom>>,
    oldest_written: Cell<Option<SystemTime>>,
}

impl Default for InfoAhead {
    fn default() -> InfoAhead {
        InfoAhead {
            at_most: Cell::new(WRITTEN_AHEAD_AT_MOST),
            targets: RefCell::default(),
            waiting: RefCell::default(),
            written: RefCell::default(),
            rooms: RefCell::default(),
            oldest_written: Cell::default(),
        }
    }
}

impl InfoAhead {
    pub(super) fn expect(&self, targets: Vec<PathBuf>) {
        self.let_go();
        self.waiting
            .replace(targets.iter().cloned().zip(0..).collect());
        self.targets.replace(targets);
    }

    pub(super) fn let_go(&self) {
        self.written.borrow_mut().clear();
        self.rooms.borrow_mut().clear();
    }

    pub(super) fn trashed(
        &self,
        work: &Work,
        current: &Path,
        target: &Path,
        usable: &Usable,
    ) -> io::Result<Trashed> {
        self.give_up_when_old();
        if self.write_from(work, target).is_err() {
            self.go_one_by_one();
        }
        self.waiting.borrow_mut().remove(target);
        let written = self.taken_from_the_written(target);
        match written.filter(|info| info.is_for(usable)) {
            Some(info) => info.moving_from(current).moved_in(),
            None => trash::trashed_as(current, target, usable),
        }
    }

    fn taken_from_the_written(&self, target: &Path) -> Option<trash::Recorded> {
        let mut written = self.written.borrow_mut();
        let taken = written.remove(target);
        if written.is_empty() {
            self.rooms.borrow_mut().clear();
        }
        taken
    }

    pub(super) fn give_up_when_old(&self) {
        let is_old = |at: SystemTime| at.elapsed().map_or(true, |age| age > self.at_most.get());
        if !self.written.borrow().is_empty() && self.oldest_written.get().is_some_and(is_old) {
            self.go_one_by_one();
        }
    }

    fn go_one_by_one(&self) {
        self.waiting.borrow_mut().clear();
        self.let_go();
    }

    fn write_from(&self, work: &Work, target: &Path) -> io::Result<()> {
        let waiting = self.waiting.borrow();
        let mut written = self.written.borrow_mut();
        let Some(&from) = waiting.get(target) else {
            return Ok(());
        };
        if written.contains_key(target) {
            return Ok(());
        }
        if !has_room_for(work.progress.left(), target.parent().unwrap_or(target))? {
            return Err(io::ErrorKind::StorageFull.into());
        }
        written.retain(|path, _| waiting.get(path).is_some_and(|&place| place > from));
        if written.is_empty() {
            self.rooms.borrow_mut().clear();
            self.oldest_written.set(Some(SystemTime::now()));
        }
        let room = work.info_files.for_batch_of(waiting.len());
        let table = MountTable::read();
        let mut fresh: HashMap<&PathBuf, trash::Recorded> = HashMap::new();
        let targets = self.targets.borrow();
        for next in &targets[from..] {
            let is_held_up = !fresh.is_empty() && work.is_held_up();
            if is_held_up || fresh.len() == room.items() {
                break;
            }
            if !waiting.contains_key(next) || written.contains_key(next) {
                continue;
            }
            let Ok(usable) = work.usable_trash_in(&table, next) else {
                continue;
            };
            fresh.insert(next, trash::recorded(next, next, &usable)?);
        }
        trash::made_durable(fresh.values_mut(), &work.hold_up());
        self.rooms.borrow_mut().push(room);
        written.extend(fresh.into_iter().map(|(path, info)| (path.clone(), info)));
        Ok(())
    }
}

fn has_room_for(left: Totals, folder: &Path) -> io::Result<bool> {
    let drive = rustix::fs::statvfs(folder)?;
    let blocks = left.bytes / drive.f_frsize.max(1) + left.items * BLOCKS_BESIDE_ITS_BYTES;
    let counts_inodes = drive.f_files > 0;
    let has_inodes = !counts_inodes || drive.f_favail > left.items * INODES_PER_ITEM;
    Ok(drive.f_bavail > blocks && has_inodes)
}
