use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use serde::{Deserialize, Serialize};

use super::counter::{Counter, InTheOpen};
use super::finding;
use super::in_use::Running;
use super::places::{Layout, Programs};
use super::plan::{Plan, SameDisk};
use super::projects::{Build, Trail};
use super::rows::Row;
use super::slots::Slot;
use super::{MOST_THREADS, Planned, planned, seconds_now};
use crate::util::fingerprint::{Fingerprint, ItemId};
use crate::util::jobs::StopFlag;
use crate::util::shared_walk::{Root, SharedWalk};
use crate::util::wire_path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in super::super) struct Removable {
    #[serde(with = "wire_path::one")]
    pub(in super::super) folder: PathBuf,
    pub(in super::super) item: ItemId,
    #[serde(default, with = "wire_path::maybe")]
    project: Option<PathBuf>,
}

impl Removable {
    #[must_use]
    pub(in super::super) fn seen(folder: &Path, project: Option<PathBuf>) -> Option<Removable> {
        let found = Fingerprint::read(folder).ok()?;
        found.is_folder().then(|| Removable {
            folder: folder.to_path_buf(),
            item: found.item(),
            project,
        })
    }

    #[must_use]
    pub(super) fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }
}

#[derive(Clone, Debug)]
pub(in super::super) struct Candidate {
    pub(in super::super) folder: PathBuf,
    pub(in super::super) item: ItemId,
    pub(in super::super) name: String,
    programs: Programs,
    held_as: PathBuf,
    may_be_in_a_container: bool,
}

impl Candidate {
    #[must_use]
    pub(in super::super) fn is_used(&self, running: &Running, moved_to: Option<&Path>) -> bool {
        running.one_of(self.programs)
            || running.holds(&self.held_as)
            || moved_to.is_some_and(|folder| running.holds(folder))
            || (self.may_be_in_a_container && running.has_containers())
    }

    #[must_use]
    pub(in super::super) fn worked_out_again(
        layout: &Layout,
        row: Row,
        seen: &[Removable],
    ) -> Vec<Candidate> {
        if !row.is_removed_by_storage() {
            return Vec::new();
        }
        let Planned { disk, plan, .. } = planned(layout);
        let mut candidates = if row == Row::OldBuilds {
            old_builds(layout, &disk, &plan, seen)
        } else {
            folders_of(&plan, row, seen)
        };
        candidates.retain(|candidate| holds_nothing_else(&plan, &candidate.folder));
        candidates
    }
}

fn holds_nothing_else(plan: &Plan, folder: &Path) -> bool {
    let mut others = plan.roots.iter().filter(|root| !root.slot.row.is_safe());
    !others.any(|root| root.path.starts_with(folder))
}

fn as_counted(folder: &Path, seen: &[Removable]) -> Option<ItemId> {
    let counted = seen.iter().find(|counted| counted.folder == folder)?;
    let found = Fingerprint::read(folder).ok()?;
    (found.is_folder() && found.item() == counted.item).then_some(counted.item)
}

fn folders_of(plan: &Plan, row: Row, seen: &[Removable]) -> Vec<Candidate> {
    let parts = plan.parts.iter().filter(|part| part.slot.row == row);
    let folders = parts.flat_map(|part| part.folders.iter().map(move |folder| (part, folder)));
    folders
        .filter_map(|(part, folder)| {
            Some(Candidate {
                item: as_counted(folder, seen)?,
                name: part.slot.item.clone().unwrap_or_default(),
                programs: part.programs,
                held_as: folder.clone(),
                folder: folder.clone(),
                may_be_in_a_container: false,
            })
        })
        .collect()
}

fn old_builds(layout: &Layout, disk: &SameDisk, plan: &Plan, seen: &[Removable]) -> Vec<Candidate> {
    let projects: BTreeSet<_> = seen
        .iter()
        .filter_map(|build| build.project.as_ref())
        .collect();
    let now = seconds_now();
    let counter = Counter::new(&plan.owners, disk.holds_subvolumes(), now);
    let nowhere = Arc::new(Slot::new(Row::Projects, None));
    let roots = projects.into_iter().filter_map(|project| {
        let is_where_it_was =
            disk.has(project) && disk.real_path(project).as_ref() == Some(project);
        let stat = rustix::fs::lstat(project)
            .ok()
            .filter(|_| is_where_it_was)?;
        let open = InTheOpen::starting_at(Trail::starting_at(project));
        Some(Root {
            path: project.clone(),
            mark: counter.root(&nowhere, plan.owners.at(project), &stat, Some(open)),
        })
    });
    let roots = roots.collect();
    let threads = if disk.turns(&layout.root) {
        1
    } else {
        MOST_THREADS
    };
    let stop = StopFlag::default();
    SharedWalk::new(&counter, &stop, &AtomicUsize::new(threads)).run(roots, threads);
    let builds = finding::old_builds(counter.builds(), None, layout, disk, now);
    builds
        .iter()
        .filter_map(|(build, _)| candidate(build, seen))
        .collect()
}

fn candidate(build: &Build, seen: &[Removable]) -> Option<Candidate> {
    let folder = build.folder.path();
    Some(Candidate {
        item: as_counted(&folder, seen)?,
        folder,
        name: build.project.folder.name(),
        programs: &[],
        held_as: build.project.folder.path(),
        may_be_in_a_container: build.project.may_run_in_containers(),
    })
}
