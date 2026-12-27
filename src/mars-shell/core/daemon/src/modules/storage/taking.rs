use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{Mode, OFlags, RenameFlags, ResolveFlags};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::counting::{Candidate, Layout, Removable, Row, Running};
use crate::util::fingerprint::{Fingerprint, ItemId};
use crate::util::helper_child::Request;
use crate::util::xdg;

mod deleting;
mod record;
#[cfg(test)]
mod tests;

use record::{Record, SetAside};

const BEHIND_OTHERS: i32 = 10;
const RECORD: &str = "mars/storage/set-aside.json";
const ASIDE: &str = ".mars-removing";
const WHOLE_PATH: ResolveFlags = ResolveFlags::BENEATH.union(ResolveFlags::NO_SYMLINKS);

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Asked {
    pub(super) row: String,
    pub(super) seen: Vec<Removable>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Left {
    pub(super) of_others: u64,
    pub(super) failed: u64,
}

impl Left {
    #[must_use]
    pub(super) fn is_nothing(self) -> bool {
        self == Left::default()
    }

    fn add(&mut self, other: Left) {
        self.of_others += other.of_others;
        self.failed += other.failed;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Taken {
    pub(super) removed: usize,
    pub(super) passed_over: usize,
    pub(super) used_by: Vec<String>,
    pub(super) left: Left,
}

struct Held {
    candidate: Candidate,
    parent: OwnedFd,
    folder: OwnedFd,
    place: SetAside,
}

struct SetAsideNow {
    held: Held,
    moved: Moved,
}

struct Parent {
    folder: OwnedFd,
    path: PathBuf,
    name: OsString,
}

enum Moved {
    Aside,
    WhereItWas,
    Not,
}

pub(super) fn take(request: Request) {
    if let Err(error) = rustix::process::nice(BEHIND_OTHERS) {
        log::debug!("storage: removing keeps its place in line: {error}");
    }
    let asked = serde_json::from_value::<Asked>(request.args.clone());
    let row = asked
        .as_ref()
        .ok()
        .and_then(|asked| Some((Row::named(&asked.row)?, &asked.seen)));
    let Some((row, seen)) = row else {
        request.fail("bad_request", "no row to remove");
        return;
    };
    let taken = removed(
        &Layout::of_this_user(),
        &xdg::state().join(RECORD),
        row,
        seen,
    );
    request.done(json!(taken));
}

fn removed(layout: &Layout, record: &Path, row: Row, seen: &[Removable]) -> Taken {
    let mut removal = Removal::begun(layout, record, row, seen);
    while let Some(next) = removal.next_set_aside() {
        removal.finish(next);
    }
    removal.taken
}

struct Removal<'run> {
    root: &'run Path,
    record: &'run Path,
    waiting: VecDeque<Candidate>,
    still_aside: Vec<SetAside>,
    taken: Taken,
}

impl<'run> Removal<'run> {
    fn begun(
        layout: &'run Layout,
        record: &'run Path,
        row: Row,
        seen: &[Removable],
    ) -> Removal<'run> {
        let still_aside = finished_what_was_left(record, &layout.root);
        write_down(record, still_aside.clone());
        let candidates = Candidate::worked_out_again(layout, row, seen);
        let running = Running::with_their_files(&layout.root);
        let mut taken = Taken {
            passed_over: seen.len().saturating_sub(candidates.len()),
            ..Taken::default()
        };
        let mut waiting = VecDeque::new();
        for candidate in candidates {
            if is_used(&candidate, running.as_ref(), None) {
                taken.keeps(&candidate);
            } else {
                waiting.push_back(candidate);
            }
        }
        Removal {
            root: &layout.root,
            record,
            waiting,
            still_aside,
            taken,
        }
    }

    fn next_set_aside(&mut self) -> Option<SetAsideNow> {
        while let Some(candidate) = self.waiting.pop_front() {
            let Some(held) = Held::of(candidate) else {
                self.taken.left.failed += 1;
                continue;
            };
            let mut places = self.still_aside.clone();
            places.push(held.place.clone());
            let moved = if write_down(self.record, places) {
                held.moved_aside()
            } else {
                Moved::WhereItWas
            };
            return Some(SetAsideNow { held, moved });
        }
        None
    }

    fn finish(&mut self, SetAsideNow { held, moved }: SetAsideNow) {
        let running = Running::with_their_files(self.root);
        let place = held.place.clone();
        held.finished(&moved, running.as_ref(), &mut self.taken);
        if is_still_aside(&place) {
            self.still_aside.push(place);
        }
        write_down(self.record, self.still_aside.clone());
    }
}

fn is_used(candidate: &Candidate, running: Option<&Running>, moved_to: Option<&Path>) -> bool {
    running.is_none_or(|running| candidate.is_used(running, moved_to))
}

fn write_down(record: &Path, places: Vec<SetAside>) -> bool {
    Record::write(record, places)
        .inspect_err(|error| log::info!("storage: no record of what is set aside: {error}"))
        .is_ok()
}

impl Taken {
    #[must_use]
    pub(super) fn everything() -> Taken {
        Taken {
            removed: 1,
            ..Taken::default()
        }
    }

    #[must_use]
    pub(super) fn took_everything(&self) -> bool {
        self.removed > 0
            && self.passed_over == 0
            && self.left.is_nothing()
            && self.used_by.is_empty()
    }

    fn keeps(&mut self, candidate: &Candidate) {
        if !self.used_by.contains(&candidate.name) {
            self.used_by.push(candidate.name.clone());
        }
    }
}

fn parent_of(folder: &Path) -> Option<Parent> {
    let inside = folder.parent()?;
    Some(Parent {
        folder: opened_whole(inside).ok()?,
        path: inside.to_path_buf(),
        name: folder.file_name()?.to_os_string(),
    })
}

fn opened_whole(path: &Path) -> io::Result<OwnedFd> {
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let top = rustix::fs::open("/", flags, Mode::empty())?;
    let below = path.strip_prefix("/").map_err(io::Error::other)?;
    if below.as_os_str().is_empty() {
        return Ok(top);
    }
    Ok(rustix::fs::openat2(
        &top,
        below,
        flags,
        Mode::empty(),
        WHOLE_PATH,
    )?)
}

fn is_it(folder: &OwnedFd, item: ItemId) -> bool {
    let is_the_users = rustix::fs::fstat(folder)
        .is_ok_and(|stat| stat.st_uid == rustix::process::geteuid().as_raw());
    is_the_users && Fingerprint::of_open(folder).is_ok_and(|found| item.is_still(found.item()))
}

fn is_named(parent: &OwnedFd, name: &Path, item: ItemId) -> bool {
    Fingerprint::read_at(parent, name).is_ok_and(|found| item.is_still(found.item()))
}

fn is_still_aside(place: &SetAside) -> bool {
    opened_whole(&place.inside).is_ok_and(|parent| is_named(&parent, place.aside(), place.item))
}

fn renamed(parent: &OwnedFd, from: &Path, to: &Path) -> Result<(), Errno> {
    rustix::fs::renameat_with(parent, from, parent, to, RenameFlags::NOREPLACE)
}

fn finished_what_was_left(record: &Path, root: &Path) -> Vec<SetAside> {
    let places = Record::read(record);
    if places.is_empty() {
        return places;
    }
    let running = Running::with_their_files(root);
    let is_held = |place: &SetAside| {
        let folder = place.folder_aside();
        running
            .as_ref()
            .is_none_or(|running| running.holds(&folder))
    };
    places
        .into_iter()
        .filter(|place| {
            let Ok(parent) = opened_whole(&place.inside) else {
                return true;
            };
            if let Ok(folder) = deleting::opened(&parent, place.aside().as_os_str())
                && is_it(&folder, place.item)
                && !is_held(place)
            {
                deleting::removed(&parent, place.aside().as_os_str(), &folder);
            }
            is_named(&parent, place.aside(), place.item)
        })
        .collect()
}

impl Held {
    fn of(candidate: Candidate) -> Option<Held> {
        let Parent {
            folder: parent,
            path: inside,
            name,
        } = parent_of(&candidate.folder)?;
        if !is_named(&parent, Path::new(&name), candidate.item) {
            return None;
        }
        let folder = deleting::opened(&parent, &name).ok()?;
        let aside = OsString::from(format!("{ASIDE}-{:x}", candidate.item.inode));
        is_it(&folder, candidate.item).then(|| Held {
            place: SetAside::new(inside, name, aside, candidate.item),
            candidate,
            parent,
            folder,
        })
    }

    fn name(&self) -> &OsStr {
        self.place.name().as_os_str()
    }

    fn moved_aside(&self) -> Moved {
        match renamed(&self.parent, self.place.name(), self.place.aside()) {
            Ok(()) if is_named(&self.parent, self.place.aside(), self.place.item) => Moved::Aside,
            Ok(()) => {
                let _whatever_that_is = self.put_back();
                Moved::Not
            }
            Err(Errno::NOSPC | Errno::DQUOT | Errno::BUSY | Errno::INVAL) => Moved::WhereItWas,
            Err(error) => {
                log::info!("storage: a folder can't be set aside: {error}");
                Moved::Not
            }
        }
    }

    fn put_back(&self) -> Result<(), Errno> {
        renamed(&self.parent, self.place.aside(), self.place.name())
            .inspect_err(|error| log::info!("storage: a folder stays set aside: {error}"))
    }

    fn finished(self, moved: &Moved, running: Option<&Running>, taken: &mut Taken) {
        let aside = self.place.folder_aside();
        let left = match moved {
            Moved::Not => {
                taken.left.failed += 1;
                return;
            }
            Moved::WhereItWas => {
                if is_used(&self.candidate, running, None) {
                    taken.keeps(&self.candidate);
                    return;
                }
                let left = deleting::emptied(&self.folder);
                let _an_empty_folder_may_stay =
                    rustix::fs::unlinkat(&self.parent, self.name(), rustix::fs::AtFlags::REMOVEDIR);
                left
            }
            Moved::Aside => {
                let is_used = is_used(&self.candidate, running, Some(&aside));
                if is_used && self.put_back() != Err(Errno::EXIST) {
                    taken.keeps(&self.candidate);
                    return;
                }
                let left =
                    deleting::removed(&self.parent, self.place.aside().as_os_str(), &self.folder);
                if !left.is_nothing() {
                    let _found_next_time = self.put_back();
                }
                left
            }
        };
        taken.removed += 1;
        taken.left.add(left);
    }
}
