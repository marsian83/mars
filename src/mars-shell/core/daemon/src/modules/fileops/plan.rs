use std::collections::HashSet;
use std::ffi::OsStr;
use std::ops::ControlFlow;
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{Access, Stat, StatVfsMountFlags};
use rustix::io::Errno;

use super::archive_edits;
use super::changing_modes;
use super::clash_list::{Clash, Reason, Side};
use super::extracting;
use super::fat::{self, Fat};
use super::job::{Halt, JobKind, Request};
use super::lane::Lane;
use super::progress::Totals;
use super::trashed;
use super::walking::{self, Folder, Identity};
use super::work::Work;
use crate::mailbox::CmdError;
use crate::util::tree_walk::{Descend, Entry, Mounts, TreeVisitor, walk_inside};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Measure {
    Walked(Totals),
    TopOnly,
}

impl Measure {
    #[must_use]
    pub(super) fn totals(self) -> Totals {
        match self {
            Measure::Walked(totals) => totals,
            Measure::TopOnly => Totals { items: 1, bytes: 0 },
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Plan {
    pub per_item: Vec<Measure>,
    pub clashes: Vec<Clash>,
    pub fat: Option<Fat>,
}

impl Plan {
    #[must_use]
    pub(super) fn totals(&self) -> Totals {
        self.per_item
            .iter()
            .map(|item| item.totals())
            .fold(Totals::default(), |sum, item| sum + item)
    }
}

fn shown_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn not_found(path: &Path) -> CmdError {
    CmdError::not_found(format!("{} isn't there", shown_name(path)))
}

pub(super) fn writable(folder: &Path) -> Result<(), CmdError> {
    let read_only = || {
        CmdError::new(
            "read_only",
            format!("{} can't be changed", shown_name(folder)),
        )
    };
    let facts = rustix::fs::statvfs(folder).map_err(|_| not_found(folder))?;
    if facts.f_flag.contains(StatVfsMountFlags::RDONLY) {
        return Err(read_only());
    }
    match rustix::fs::access(folder, Access::WRITE_OK) {
        Ok(()) => Ok(()),
        Err(Errno::ACCESS | Errno::PERM | Errno::ROFS) => Err(read_only()),
        Err(_) => Err(not_found(folder)),
    }
}

#[must_use]
pub(super) fn stays_on_device(source: &Stat, into: &Folder) -> bool {
    into.stat().is_ok_and(|into| into.st_dev == source.st_dev)
}

fn folders_holding(into: &Folder) -> Result<HashSet<Identity>, Errno> {
    let mut chain = HashSet::new();
    let mut folder = into.parent()?;
    let mut identity = Identity::of(&into.stat()?);
    while chain.insert(identity) {
        identity = Identity::of(&folder.stat()?);
        folder = folder.parent()?;
    }
    Ok(chain)
}

pub(super) fn admitted(request: &Request) -> Result<Option<Lane>, CmdError> {
    if request.kind.works_in_a_trash() {
        return trashed::admitted(request);
    }
    if request.kind == JobKind::Permissions {
        return changing_modes::admitted(request).map(|()| None);
    }
    if request.kind == JobKind::Extract {
        return extracting::admitted(request);
    }
    if request.kind == JobKind::ArchiveEdit {
        return archive_edits::admitted(request);
    }
    extracting::refuse_changes_inside(request)?;
    let mut lanes = Vec::new();
    let into = match &request.into {
        Some(into) => {
            let folder = Folder::open(into).map_err(|_| not_found(into))?;
            writable(into)?;
            Some(folder)
        }
        None => None,
    };
    let holding = into
        .as_ref()
        .filter(|_| request.kind != JobKind::Link)
        .map(folders_holding)
        .transpose()
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    for source in &request.sources {
        let Some((parent, stat)) = found_unless_retried(request, source)? else {
            continue;
        };
        if holding
            .as_ref()
            .is_some_and(|chain| walking::is_folder(&stat) && chain.contains(&Identity::of(&stat)))
        {
            return Err(CmdError::new(
                "into_itself",
                format!("{} can't go inside itself", shown_name(source)),
            ));
        }
        if into.is_none() {
            writable(&parent.path)?;
        }
        let target_device = match &into {
            Some(into) => into.stat().map_err(|_| not_found(&into.path))?.st_dev,
            None => stat.st_dev,
        };
        lanes.push(Lane {
            source_device: stat.st_dev,
            target_device,
            archive: None,
        });
    }
    let renames_only = request.kind == JobKind::Trash
        || request.kind == JobKind::Move
            && lanes
                .iter()
                .all(|lane| lane.source_device == lane.target_device);
    Ok(lanes.first().copied().filter(|_| !renames_only))
}

fn found_unless_retried(
    request: &Request,
    source: &Path,
) -> Result<Option<(Folder, Stat)>, CmdError> {
    let found = Folder::holding(source).and_then(|(parent, name)| {
        let stat = parent.stat_of(&name)?;
        Ok((parent, stat))
    });
    match found {
        Ok(found) => Ok(Some(found)),
        Err(_) if request.retrying => Ok(None),
        Err(_) => Err(not_found(source)),
    }
}

pub(super) fn scanned(work: &Work, into: Option<&Folder>) -> Result<Plan, Halt> {
    scanned_for(work, into, into.and_then(Fat::of))
}

pub(super) fn scanned_for(
    work: &Work,
    into: Option<&Folder>,
    fat: Option<Fat>,
) -> Result<Plan, Halt> {
    let mut scan = Scan {
        work,
        fat,
        top: PathBuf::new(),
        found: Vec::new(),
    };
    let mut per_item = Vec::new();
    for source in &work.request.sources {
        work.checkpoint()?;
        let Ok((parent, name)) = Folder::holding(source) else {
            per_item.push(Measure::Walked(Totals::default()));
            continue;
        };
        scan.top.clone_from(&parent.path);
        let measure = match work.request.kind {
            JobKind::Link
            | JobKind::Trash
            | JobKind::Delete
            | JobKind::Undo
            | JobKind::Restore
            | JobKind::Purge
            | JobKind::Empty
            | JobKind::Extract
            | JobKind::Rename => Measure::TopOnly,
            JobKind::Move if renames_in_place(&parent, &name, into) => Measure::TopOnly,
            JobKind::Copy
            | JobKind::Move
            | JobKind::Duplicate
            | JobKind::ArchiveEdit
            | JobKind::Compress => {
                Measure::Walked(scan.tree_totals(&parent, &name, Mounts::Cross)?)
            }
            JobKind::Permissions => Measure::Walked(Totals {
                bytes: 0,
                ..scan.tree_totals(&parent, &name, Mounts::StayOnDevice)?
            }),
        };
        per_item.push(measure);
        if let Some(into) = into {
            scan.clashes(&parent, &name, into)?;
        }
    }
    Ok(Plan {
        per_item,
        clashes: scan.found,
        fat: scan.fat,
    })
}

fn renames_in_place(parent: &Folder, name: &OsStr, into: Option<&Folder>) -> bool {
    let (Some(into), Ok(source)) = (into, parent.stat_of(name)) else {
        return false;
    };
    stays_on_device(&source, into)
}

pub(super) fn item_totals(work: &Work, folder: &Folder, name: &OsStr) -> Result<Totals, Halt> {
    let mut scan = Scan {
        work,
        fat: None,
        top: folder.path.clone(),
        found: Vec::new(),
    };
    scan.tree_totals(folder, name, Mounts::Cross)
}

pub(super) fn clashes_on_return(
    work: &Work,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
    target: &OsStr,
) -> Result<Vec<Clash>, Halt> {
    let mut scan = Scan {
        work,
        fat: None,
        top: from.path.clone(),
        found: Vec::new(),
    };
    scan.clashes_as(from, name, into, target)?;
    Ok(scan.found)
}

struct Scan<'work> {
    work: &'work Work,
    fat: Option<Fat>,
    top: PathBuf,
    found: Vec<Clash>,
}

impl Scan<'_> {
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.top)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned()
    }

    fn tree_totals(
        &mut self,
        folder: &Folder,
        name: &OsStr,
        mounts: Mounts,
    ) -> Result<Totals, Halt> {
        self.work.checkpoint()?;
        let Ok(stat) = folder.stat_of(name) else {
            return Ok(Totals::default());
        };
        self.check_name(name, folder.path_of(name), &stat);
        let mut counting = Counting {
            scan: self,
            totals: Totals::default(),
        };
        counting.add(&stat);
        let Some(inside) = walking::is_folder(&stat)
            .then(|| folder.child(name).ok())
            .flatten()
        else {
            return Ok(counting.totals);
        };
        match walk_inside(inside.as_fd(), &inside.path, mounts, &mut counting) {
            ControlFlow::Continue(()) => Ok(counting.totals),
            ControlFlow::Break(halt) => Err(halt),
        }
    }

    fn check_name(&mut self, name: &OsStr, path: PathBuf, stat: &Stat) {
        let Some(proposed) = self.fat.and_then(|_| fat::proposed_name(name)) else {
            return;
        };
        self.found.push(Clash {
            name: self.relative(&path),
            source: Side::of(path, stat),
            reason: Reason::BadName(proposed),
        });
    }

    fn clashes(&mut self, from: &Folder, name: &OsStr, into: &Folder) -> Result<(), Halt> {
        self.clashes_as(from, name, into, name)
    }

    fn clashes_as(
        &mut self,
        from: &Folder,
        name: &OsStr,
        into: &Folder,
        target: &OsStr,
    ) -> Result<(), Halt> {
        self.work.checkpoint()?;
        let (Ok(ours), Ok(theirs)) = (from.stat_of(name), into.stat_of(target)) else {
            return Ok(());
        };
        if Identity::of(&ours) == Identity::of(&theirs) {
            return Ok(());
        }
        let merges = self.work.request.kind != JobKind::Link
            && walking::is_folder(&ours)
            && walking::is_folder(&theirs);
        if !merges {
            let path = from.path_of(name);
            self.found.push(Clash {
                name: self.relative(&path),
                source: Side::of(path, &ours),
                reason: Reason::Exists(Side::of(into.path_of(target), &theirs)),
            });
            return Ok(());
        }
        let (Ok(ours), Ok(theirs)) = (from.child(name), into.child(target)) else {
            return Ok(());
        };
        for child in ours.names().unwrap_or_default() {
            self.clashes(&ours, &child, &theirs)?;
        }
        Ok(())
    }
}

struct Counting<'scan, 'work> {
    scan: &'scan mut Scan<'work>,
    totals: Totals,
}

impl Counting<'_, '_> {
    fn add(&mut self, stat: &Stat) {
        self.totals.items += 1;
        if !walking::is_folder(stat) {
            self.totals.bytes += walking::size_of(stat);
        }
    }
}

impl TreeVisitor for Counting<'_, '_> {
    type Stop = Halt;

    fn entered(&mut self, entry: &Entry<'_>) -> ControlFlow<Halt, Descend> {
        if let Err(halt) = self.scan.work.checkpoint() {
            return ControlFlow::Break(halt);
        }
        let name = OsStr::from_bytes(entry.name.to_bytes());
        self.scan.check_name(name, entry.path(), entry.stat);
        self.add(entry.stat);
        ControlFlow::Continue(Descend::Into)
    }

    fn unreadable(&mut self, _path: &Path) {}
}
