use std::array;
use std::ffi::{CStr, CString};
use std::mem;
use std::os::fd::BorrowedFd;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rustix::fs::{FileType, Stat};

use super::loose::{Loose, LooseFile};
use super::owners::{Owner, Owners, Spot};
use super::projects::{Beside, Build, BuildKind, Contents, Project, Trail, is_really_a_build};
use super::rows::{ROWS, Row};
use super::slots::{LinkedFiles, Slot, bytes_on_disk};
use crate::util::shared_walk::FolderCounter;
use crate::util::tree_walk::{file_type, is_folder};

const SNAPSHOTS: &CStr = c".snapshots";
const GIT_FOLDER: &CStr = c".git";

pub(super) struct InTheOpen {
    pub(super) folder: Arc<Trail>,
    pub(super) project: Option<Arc<Project>>,
    pub(super) looks_like: Option<BuildKind>,
    pub(super) may_be_a_project: bool,
    pub(super) is_downloads: bool,
    pub(super) beside: Beside,
}

impl InTheOpen {
    #[must_use]
    pub(super) fn starting_at(folder: Arc<Trail>) -> InTheOpen {
        InTheOpen {
            folder,
            project: None,
            looks_like: None,
            may_be_a_project: true,
            is_downloads: false,
            beside: Beside::default(),
        }
    }
}

enum Inside {
    Nothing,
    Open(InTheOpen),
    Build(Arc<Contents>),
}

struct Itself {
    bytes: u64,
    changed: i64,
    device: u64,
    inode: u64,
}

pub(super) struct Mark {
    slot: Arc<Slot>,
    waits_for: Row,
    spot: Option<Spot>,
    itself: Itself,
    inside: Inside,
    gathered: u64,
}

pub(super) struct Counter<'run> {
    owners: &'run Owners,
    enters_subvolumes: bool,
    now: i64,
    user: u32,
    folders_left: [AtomicUsize; ROWS.len()],
    linked: LinkedFiles,
    builds: Mutex<Vec<Build>>,
    loose: Mutex<Vec<LooseFile>>,
    made_on_the_way: Mutex<Vec<Arc<Slot>>>,
    loose_slots: [(Loose, Arc<Slot>); 2],
}

fn kept<T>(list: &Mutex<Vec<T>>, item: T) {
    list.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(item);
}

impl<'run> Counter<'run> {
    #[must_use]
    pub(super) fn new(owners: &'run Owners, enters_subvolumes: bool, now: i64) -> Counter<'run> {
        let loose_slots = [Loose::Installer, Loose::Unfinished]
            .map(|kind| (kind, Arc::new(Slot::new(kind.row(), None))));
        let slots = loose_slots
            .iter()
            .map(|(_, slot)| Arc::clone(slot))
            .collect();
        Counter {
            owners,
            enters_subvolumes,
            now,
            user: rustix::process::getuid().as_raw(),
            folders_left: array::from_fn(|_| AtomicUsize::new(0)),
            linked: LinkedFiles::new(),
            builds: Mutex::default(),
            loose: Mutex::default(),
            made_on_the_way: Mutex::new(slots),
            loose_slots,
        }
    }

    #[must_use]
    pub(super) fn root(
        &self,
        slot: &Arc<Slot>,
        spot: Option<Spot>,
        stat: &Stat,
        open: Option<InTheOpen>,
    ) -> Mark {
        self.mark(slot, spot, stat, open.map_or(Inside::Nothing, Inside::Open))
    }

    #[must_use]
    pub(super) fn is_counted(&self, row: Row) -> bool {
        self.folders_left[row as usize].load(Ordering::Acquire) == 0 && !self.linked.wait_for(row)
    }

    #[must_use]
    pub(super) fn slots_made_on_the_way(&self) -> Vec<Arc<Slot>> {
        self.made_on_the_way
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[must_use]
    pub(super) fn builds(&self) -> Vec<Build> {
        mem::take(&mut *self.builds.lock().unwrap_or_else(PoisonError::into_inner))
    }

    #[must_use]
    pub(super) fn loose_files(&self) -> Vec<LooseFile> {
        mem::take(&mut *self.loose.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(super) fn settle_linked_files(&self) {
        self.linked.settle_the_rest();
    }

    fn mark(&self, slot: &Arc<Slot>, spot: Option<Spot>, stat: &Stat, inside: Inside) -> Mark {
        self.folders_left[slot.row as usize].fetch_add(1, Ordering::AcqRel);
        Mark {
            slot: Arc::clone(slot),
            waits_for: slot.row,
            spot,
            itself: Itself {
                bytes: bytes_on_disk(stat),
                changed: stat.st_mtime,
                device: stat.st_dev,
                inode: stat.st_ino,
            },
            inside,
            gathered: 0,
        }
    }

    fn slot_for(&self, slot: Slot) -> Arc<Slot> {
        let slot = Arc::new(slot);
        kept(&self.made_on_the_way, Arc::clone(&slot));
        slot
    }

    fn becomes_a_build(&self, mark: &mut Mark, open: InTheOpen, names: &[CString]) {
        let Some(project) = open.project else {
            return;
        };
        let slot = self.slot_for(Slot::of_a_build(mark.itself.inode, &mark.slot));
        mark.slot = Arc::clone(&slot);
        let contents = Arc::new(Contents::default());
        look_into_a_build(&contents, mark.itself.changed, names);
        mark.inside = Inside::Build(Arc::clone(&contents));
        let build = Build {
            folder: open.folder,
            project,
            contents,
            slot,
        };
        kept(&self.builds, build);
    }

    fn is_put_with_loose_files(&self, mark: &Mark, name: &CStr, stat: &Stat) -> bool {
        let Inside::Open(open) = &mark.inside else {
            return false;
        };
        let Some(kind) = Loose::of(name, stat, self.now).filter(|_| open.is_downloads) else {
            return false;
        };
        for (_, slot) in self.loose_slots.iter().filter(|(other, _)| *other == kind) {
            slot.add(bytes_on_disk(stat));
        }
        let file = LooseFile {
            kind,
            path: open.folder.down_to(name).path(),
            bytes: bytes_on_disk(stat),
            changed: stat.st_mtime,
        };
        kept(&self.loose, file);
        true
    }
}

fn look_into_a_build(contents: &Contents, changed: i64, names: &[CString]) {
    contents.touched(changed);
    if names.iter().any(|name| name.as_c_str() == GIT_FOLDER) {
        contents.may_hold_work();
    }
}

fn folder_inside(mark: &Mark, name: &CStr) -> Inside {
    match &mark.inside {
        Inside::Open(open) if name != GIT_FOLDER => Inside::Open(InTheOpen {
            project: open.project.clone(),
            looks_like: open.beside.makes(name),
            ..InTheOpen::starting_at(open.folder.down_to(name))
        }),
        Inside::Build(contents) => Inside::Build(Arc::clone(contents)),
        Inside::Open(_) | Inside::Nothing => Inside::Nothing,
    }
}

fn touch(mark: &Mark, changed: i64) {
    match &mark.inside {
        Inside::Open(InTheOpen {
            project: Some(project),
            ..
        }) => project.touched(changed),
        Inside::Build(contents) => contents.touched(changed),
        Inside::Open(_) | Inside::Nothing => {}
    }
}

impl FolderCounter for Counter<'_> {
    type Mark = Mark;

    fn opened(&self, mark: &mut Mark, folder: BorrowedFd<'_>, names: &[CString]) {
        let mut open = match mem::replace(&mut mark.inside, Inside::Nothing) {
            Inside::Open(open) => open,
            Inside::Build(contents) => {
                look_into_a_build(&contents, mark.itself.changed, names);
                mark.inside = Inside::Build(contents);
                return;
            }
            Inside::Nothing => return,
        };
        open.beside = Beside::of(names);
        let name = open.folder.name();
        if open.project.is_some() && is_really_a_build(open.looks_like, &name, folder, names) {
            self.becomes_a_build(mark, open, names);
            return;
        }
        if open.project.is_none() && open.beside.git && open.may_be_a_project {
            open.project = Some(Project::in_folder(&open.folder));
            if mark.slot.row == Row::Files {
                mark.slot = self.slot_for(Slot::new(
                    Row::Projects,
                    Some(open.folder.path().to_string_lossy().into_owned()),
                ));
            }
        }
        if let Some(project) = &open.project {
            project.touched(mark.itself.changed);
            if open.beside.containers {
                project.has_files_for_containers();
            }
        }
        mark.inside = Inside::Open(open);
    }

    fn avoids(&self, mark: &Mark, name: &CStr) -> bool {
        name == SNAPSHOTS
            || mark
                .spot
                .and_then(|spot| self.owners.inside(spot, name))
                .is_some_and(|spot| self.owners.owner(spot) != Owner::TheFolderAbove)
    }

    fn found(&self, mark: &mut Mark, name: &CStr, stat: &Stat) -> Option<Mark> {
        if let Inside::Build(contents) = &mark.inside
            && stat.st_uid != self.user
        {
            contents.may_hold_work();
        }
        if is_folder(stat) {
            let is_elsewhere = stat.st_dev != mark.itself.device && !self.enters_subvolumes;
            let spot = mark.spot.and_then(|spot| self.owners.inside(spot, name));
            let inside = folder_inside(mark, name);
            return (!is_elsewhere).then(|| self.mark(&mark.slot, spot, stat, inside));
        }
        touch(mark, stat.st_mtime);
        if let Inside::Build(contents) = &mark.inside
            && file_type(stat) == FileType::RegularFile
        {
            contents.was_read(name, stat.st_atime);
        }
        if stat.st_nlink > 1 {
            self.linked.seen(stat, &mark.slot);
        } else if stat.st_uid != self.user && mark.slot.row.is_removed_by_storage() {
            mark.slot.add_tied(bytes_on_disk(stat));
        } else if !self.is_put_with_loose_files(mark, name, stat) {
            mark.gathered += bytes_on_disk(stat);
        }
        None
    }

    fn unreadable(&self, mark: &mut Mark) {
        match &mark.inside {
            Inside::Open(InTheOpen {
                project: Some(project),
                ..
            }) => project.has_places_nobody_could_read(),
            Inside::Build(contents) => contents.may_hold_work(),
            Inside::Open(_) | Inside::Nothing => {}
        }
    }

    fn closed(&self, mark: Mark) {
        mark.slot.add(mark.gathered + mark.itself.bytes);
        self.folders_left[mark.waits_for as usize].fetch_sub(1, Ordering::AcqRel);
    }
}
