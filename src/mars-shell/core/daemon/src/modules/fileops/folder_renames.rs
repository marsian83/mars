use std::collections::{HashMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::path::Path;

use rustix::io::Errno;

use super::job::{Halt, ItemError, ProblemCode};
use super::manifest::Contents;
use super::mounts::{self, MountKind};
use super::placing::Placer;
use super::removing::name_text;
use super::undo::Undoable;
use super::undoing;
use super::walking::{Folder, Identity};
use super::work::Work;
use crate::util::fingerprint::Fingerprint;

const TAKEN_NOW: &str = "Another item has this name now, so it kept its old name";
const OLD_NAME_TAKEN: &str = "Another item has its old name now, so it stayed";
const HELD_BY_A_FAILED_ONE: &str =
    "The item holding its new name couldn't be renamed, so it kept its name";
const NO_SAFE_RENAME: &str = "This place can't rename without risking another file";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Forward,
    Back,
}

#[derive(Debug)]
pub(super) struct Step {
    pub original: OsString,
    pub to: OsString,
    pub expected: Option<Fingerprint>,
}

struct Pending {
    step: Step,
    current: OsString,
    done: bool,
}

pub(super) struct FolderRenames<'work> {
    work: &'work Work,
    folder: Folder,
    placer: Placer,
    folds_case: bool,
    direction: Direction,
    steps: Vec<Pending>,
    holders: HashMap<OsString, usize>,
    awaited: HashMap<OsString, usize>,
    ready: VecDeque<usize>,
}

impl<'work> FolderRenames<'work> {
    pub(super) fn run(
        work: &'work Work,
        folder: &Path,
        steps: Vec<Step>,
        direction: Direction,
    ) -> Result<(), Halt> {
        let opened = match Folder::open(folder) {
            Ok(opened) => opened,
            Err(error) => return folder_not_opened(work, folder, &steps, error),
        };
        let (folds_case, kind) = work.with_mount_table(|table| {
            let file_system = table
                .mount_inside(folder)
                .map_or("", |mount| mount.file_system.as_str());
            (
                mounts::folds_case(file_system),
                MountKind::within(table, folder),
            )
        });
        let mut renames = FolderRenames {
            work,
            folder: opened,
            placer: Placer::new(work.id, kind),
            folds_case,
            direction,
            steps: Vec::with_capacity(steps.len()),
            holders: HashMap::new(),
            awaited: HashMap::new(),
            ready: VecDeque::new(),
        };
        renames.take(steps);
        let outcome = renames.every_step();
        renames.left_waiting(outcome.is_ok());
        outcome
    }

    fn take(&mut self, steps: Vec<Step>) {
        for (at, step) in steps.into_iter().enumerate() {
            self.holders.insert(self.key(&step.original), at);
            self.awaited.insert(self.key(&step.to), at);
            self.steps.push(Pending {
                current: step.original.clone(),
                step,
                done: false,
            });
        }
        self.ready = (0..self.steps.len())
            .filter(|at| !self.blocked(*at))
            .collect();
    }

    fn key(&self, name: &OsStr) -> OsString {
        if self.folds_case {
            OsString::from(name.to_string_lossy().to_lowercase())
        } else {
            name.to_os_string()
        }
    }

    fn holder_of_target(&self, at: usize) -> Option<usize> {
        let target = self.key(&self.steps[at].step.to);
        self.holders
            .get(&target)
            .copied()
            .filter(|holder| *holder != at)
    }

    fn blocked(&self, at: usize) -> bool {
        self.holder_of_target(at).is_some()
    }

    fn every_step(&mut self) -> Result<(), Halt> {
        loop {
            while let Some(at) = self.ready.pop_front() {
                self.work.checkpoint()?;
                self.finish(at)?;
            }
            let Some(at) = self.one_in_a_cycle() else {
                return Ok(());
            };
            self.work.checkpoint()?;
            self.set_aside(at)?;
        }
    }

    fn one_in_a_cycle(&self) -> Option<usize> {
        (0..self.steps.len())
            .filter(|at| !self.steps[*at].done)
            .find(|at| self.cycles_back(*at))
    }

    fn cycles_back(&self, start: usize) -> bool {
        let mut at = start;
        for _ in 0..self.steps.len() {
            let Some(holder) = self.holder_of_target(at) else {
                return false;
            };
            if self.steps[holder].done {
                return false;
            }
            if holder == start {
                return true;
            }
            at = holder;
        }
        false
    }

    fn finish(&mut self, at: usize) -> Result<(), Halt> {
        let shown = self.folder.path_of(&self.steps[at].step.original);
        self.work.progress.set_current(name_text(&shown));
        let landed = self.moved(at)?;
        self.ended(at);
        let left = std::mem::take(&mut self.steps[at].current);
        if landed {
            self.release(&left);
            self.record(at);
        } else if left != self.steps[at].step.original {
            self.put_back(&left, &self.steps[at].step.original);
        } else if self.folder.stat_of(&left).is_err() {
            self.release(&left);
        }
        Ok(())
    }

    fn ended(&mut self, at: usize) {
        self.steps[at].done = true;
        self.work.progress.add_item();
    }

    fn release(&mut self, name: &OsStr) {
        let key = self.key(name);
        self.holders.remove(&key);
        if let Some(&waiting) = self.awaited.get(&key)
            && !self.steps[waiting].done
            && !self.blocked(waiting)
        {
            self.ready.push_back(waiting);
        }
    }

    fn reported_as_changed(&self, at: usize) -> bool {
        let pending = &self.steps[at];
        let Some(expected) = &pending.step.expected else {
            return false;
        };
        let still_there = Fingerprint::read_at(&self.folder, &pending.current)
            .is_ok_and(|now| now.same_item(expected));
        if !still_there {
            undoing::changed(self.work, &self.folder.path_of(&pending.current));
        }
        !still_there
    }

    fn moved(&self, at: usize) -> Result<bool, Halt> {
        if self.reported_as_changed(at) {
            return Ok(false);
        }
        let Pending { step, current, .. } = &self.steps[at];
        match self
            .placer
            .renamed(&self.folder, current, &self.folder, &step.to)
        {
            Ok(()) => Ok(true),
            Err(Errno::EXIST) if self.is_itself(current, &step.to) => self.moved_through_aside(at),
            Err(error) => self.refused(at, error).map(|()| false),
        }
    }

    fn is_itself(&self, name: &OsStr, other: &OsStr) -> bool {
        match (self.folder.stat_of(name), self.folder.stat_of(other)) {
            (Ok(one), Ok(two)) => Identity::of(&one) == Identity::of(&two),
            _ => false,
        }
    }

    fn moved_through_aside(&self, at: usize) -> Result<bool, Halt> {
        let Pending { step, current, .. } = &self.steps[at];
        let aside = self.placer.aside_name(&step.to);
        self.work.journal_temp_folder(&self.folder.path);
        if let Err(error) = self
            .placer
            .renamed(&self.folder, current, &self.folder, &aside)
        {
            return self.refused(at, error).map(|()| false);
        }
        match self
            .placer
            .renamed(&self.folder, &aside, &self.folder, &step.to)
        {
            Ok(()) => Ok(true),
            Err(error) => {
                self.put_back(&aside, current);
                self.refused(at, error).map(|()| false)
            }
        }
    }

    fn set_aside(&mut self, at: usize) -> Result<(), Halt> {
        if self.reported_as_changed(at) {
            self.ended(at);
            return Ok(());
        }
        let aside = self.placer.aside_name(&self.steps[at].step.to);
        self.work.journal_temp_folder(&self.folder.path);
        let renamed =
            self.placer
                .renamed(&self.folder, &self.steps[at].current, &self.folder, &aside);
        if let Err(error) = renamed {
            self.ended(at);
            return self.refused(at, error);
        }
        let original = std::mem::replace(&mut self.steps[at].current, aside);
        self.release(&original);
        Ok(())
    }

    fn refused(&self, at: usize, error: Errno) -> Result<(), Halt> {
        let step = &self.steps[at].step;
        let (path, taken) = match self.direction {
            Direction::Forward => (self.folder.path_of(&step.original), TAKEN_NOW),
            Direction::Back => (self.folder.path_of(&step.to), OLD_NAME_TAKEN),
        };
        match error {
            Errno::EXIST => self.work.problem(&path, ProblemCode::Exists, taken.into()),
            Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP => {
                self.work
                    .problem(&path, ProblemCode::Failed, NO_SAFE_RENAME.into());
            }
            error => self.work.noted(&path, Err(ItemError::from(error)))?,
        }
        Ok(())
    }

    fn record(&self, at: usize) {
        if self.direction == Direction::Back {
            return;
        }
        let step = &self.steps[at].step;
        let came_from = self.folder.path_of(&step.original);
        if let Ok(print) = Fingerprint::read_at(&self.folder, &step.to) {
            self.work.undoable(Undoable::Placed {
                now_at: self.folder.path_of(&step.to),
                came_from: came_from.clone(),
                print,
                contents: Contents::Unlisted,
                copied_from: None,
            });
        }
        self.work.journal_finished(&came_from);
    }

    fn left_waiting(&self, reported: bool) {
        for pending in self.steps.iter().filter(|pending| !pending.done) {
            let original = &pending.step.original;
            if pending.current != *original {
                self.put_back(&pending.current, original);
            }
            if reported {
                let path = self.folder.path_of(original);
                self.work
                    .problem(&path, ProblemCode::Exists, HELD_BY_A_FAILED_ONE.into());
                self.work.progress.add_item();
            }
        }
    }

    fn put_back(&self, aside: &OsStr, original: &OsStr) {
        let back = match self
            .placer
            .renamed(&self.folder, aside, &self.folder, original)
        {
            Ok(()) => return,
            Err(Errno::EXIST) => self
                .placer
                .kept_both(&self.folder, aside, &self.folder, original),
            Err(error) => Err(error),
        };
        let (code, msg) = match back {
            Ok(kept) => (
                ProblemCode::KeptBoth,
                format!(
                    "Its old name was taken, so it is {} now",
                    kept.to_string_lossy()
                ),
            ),
            Err(error) => (
                ProblemCode::Failed,
                format!(
                    "It was left hidden as {} ({error})",
                    self.folder.path_of(aside).display()
                ),
            ),
        };
        self.work.problem(&self.folder.path_of(original), code, msg);
    }
}

fn folder_not_opened(work: &Work, folder: &Path, steps: &[Step], error: Errno) -> Result<(), Halt> {
    for step in steps {
        work.noted(&folder.join(&step.original), Err(ItemError::from(error)))?;
        work.progress.add_item();
    }
    Ok(())
}
