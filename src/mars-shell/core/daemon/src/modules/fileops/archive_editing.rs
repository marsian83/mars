use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::fs::{Mode, OFlags, RenameFlags};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use super::super::files::archive::index::{Index, NodeKind};
use super::super::files::archive::path::{joined, name_of, parent_of};
use super::super::files::archive::rebuild::{self, Changes, Plan, Tool};
use super::super::files::archive::unpack::bomb_limit;
use super::super::files::trash::{self, MountTable, Untrashable};
use super::archive_calls::{answer_of, called};
use super::archive_edits::Edit;
use super::clash_list::{Clash, Reason, Side};
use super::job::{ClashAnswer, Halt, ItemError, LandedAs, Phase, ProblemCode};
use super::manifest::Contents;
use super::metadata;
use super::mounts::MountKind;
use super::placing::{self, Swapped, Unswapped, Way};
use super::plan;
use super::progress::Totals;
use super::removing;
use super::tree_copy::{Building, Copier, Landing};
use super::undo::Undoable;
use super::walking::{self, Folder};
use super::went_in::{Fate, WentIn};
use super::work::Work;
use crate::util::fingerprint::Fingerprint;
use crate::util::helper::Call;
use crate::util::wire_path::wire_path;

const LINGERS_AFTER_A_CALL: Duration = Duration::from_secs(1);
const PRIVATE_FOLDER: u32 = 0o700;
const STAGED: &str = ".mars-staged";
const CHECKED: &str = ".mars-checked";
const SEVEN_ZIP_FORMAT: &str = "7-Zip";

struct Staged {
    inner: String,
    source: Option<Source>,
}

struct Source {
    path: PathBuf,
    moving: bool,
    whole: bool,
}

struct Editing<'work> {
    work: &'work Work,
    runtime: Handle,
    archive: PathBuf,
    folder: Folder,
    name: OsString,
    print: Fingerprint,
    unlocked_as: Option<Fingerprint>,
    copier: Copier<'work>,
    index: Index,
    password: Option<String>,
    header_encrypted: bool,
    work_folder: Option<Folder>,
    staged: String,
    went_in: WentIn,
}

pub(super) fn edit_all(work: &Work) -> Result<(), Halt> {
    work.enter(Phase::Scanning);
    let Some(archive) = work.request.into.clone() else {
        return Ok(());
    };
    let Some(runtime) = work.runtime.clone() else {
        work.problem(
            &archive,
            ProblemCode::Failed,
            "No helper can run here".into(),
        );
        return Ok(());
    };
    let (folder, name) = match Folder::holding(&archive) {
        Ok(found) => found,
        Err(error) => return work.noted(&archive, Err(ItemError::from(error))),
    };
    let print = match Fingerprint::read_at(&folder, &name) {
        Ok(print) => print,
        Err(error) => return work.noted(&archive, Err(ItemError::from(error))),
    };
    let unlocked_as = Fingerprint::read_through_links(&archive).ok();
    let password = unlocked_as.and_then(|identity| work.unlocked.password_of(identity));
    let mut editing = Editing {
        work,
        runtime,
        copier: Copier::new(work, MountKind::of(&archive)),
        archive,
        folder,
        name,
        print,
        unlocked_as,
        index: Index::new(""),
        password,
        header_encrypted: false,
        work_folder: None,
        staged: STAGED.to_string(),
        went_in: WentIn::default(),
    };
    let outcome = editing.run();
    let cleaned = editing.copier.placer.clean_up();
    outcome.and_then(|()| work.noted(&editing.archive, cleaned))
}

impl Editing<'_> {
    fn run(&mut self) -> Result<(), Halt> {
        if !self.listed()? {
            return Ok(());
        }
        let Some(tool) = self.index.tool else {
            self.refuse(
                ProblemCode::ReadOnly,
                "Archives of this kind open read-only",
            );
            return Ok(());
        };
        let adding = plan::scanned(self.work, None)?.totals().bytes;
        let expected = self.print.size() + adding;
        let rewriting = rewritten_bytes(tool, self.print.size(), adding);
        if !self.has_room(adding + rewriting) {
            return Err(Halt::Told);
        }
        self.work.progress.set_totals(Totals {
            items: self.work.request.edits.len() as u64,
            bytes: adding + rewriting,
        });
        if let Err(error) = self.made_work_folder() {
            return self.work.noted(&self.archive, Err(error));
        }
        self.work.enter(Phase::Running);
        let mut changes = Changes::default();
        let staged = self.staged_all()?;
        let added = self.answered(tool, staged, &mut changes.removes)?;
        changes.adds = added.iter().map(|top| top.inner.clone()).collect();
        self.edits_by_name(tool, &mut changes);
        if changes.is_empty() || !self.unlocked(tool, &changes)? {
            return Ok(());
        }
        let plan = Plan {
            tool,
            print: self.print,
            output: self.name.to_string_lossy().into_owned(),
            staged: self.staged.clone(),
            changes,
            password: self.password.clone(),
            header_encrypted: self.header_encrypted,
            expected,
        };
        if self.rebuilt(&plan, adding, rewriting)? && self.swapped_in()? {
            self.moved_sources_away(&added);
        }
        Ok(())
    }

    fn refuse(&self, code: ProblemCode, msg: &str) {
        self.work.problem(&self.archive, code, msg.to_string());
    }

    fn has_room(&self, needed: u64) -> bool {
        let Ok(facts) = rustix::fs::fstatvfs(&self.folder) else {
            return true;
        };
        let free = facts.f_bavail.saturating_mul(facts.f_frsize);
        if free >= needed {
            return true;
        }
        self.refuse(
            ProblemCode::NoSpace,
            &format!("Rewriting it needs {needed} bytes free; the disk has {free}"),
        );
        false
    }

    fn made_work_folder(&mut self) -> Result<(), ItemError> {
        let temp = self.copier.placer.temp_name(&self.name);
        self.work.journal_temp_folder(&self.folder.path);
        rustix::fs::mkdirat(&self.folder, &temp, Mode::from_raw_mode(PRIVATE_FOLDER))?;
        self.copier.placer.track(&self.folder, &temp);
        let work_folder = self.folder.child(&temp)?;
        let mut number = 1;
        while self.index.node(&self.staged).is_some() {
            number += 1;
            self.staged = format!("{STAGED}-{number}");
        }
        rustix::fs::mkdirat(
            &work_folder,
            self.staged.as_str(),
            Mode::from_raw_mode(PRIVATE_FOLDER),
        )?;
        self.work_folder = Some(work_folder);
        Ok(())
    }

    fn work_folder(&self) -> Result<&Folder, ItemError> {
        self.work_folder
            .as_ref()
            .ok_or(ItemError::Halt(Halt::Canceled))
    }

    fn staged_folder(&self, inner: &str) -> Result<Folder, ItemError> {
        let mut folder = self.work_folder()?.child(OsStr::new(&self.staged))?;
        for part in inner.split('/').filter(|part| !part.is_empty()) {
            match rustix::fs::mkdirat(&folder, part, Mode::from_raw_mode(PRIVATE_FOLDER)) {
                Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                Err(error) => return Err(error.into()),
            }
            folder = folder.child(OsStr::new(part))?;
        }
        Ok(folder)
    }

    fn staged_all(&mut self) -> Result<Vec<Staged>, Halt> {
        let mut staged = Vec::new();
        for edit in self.work.request.edits.clone() {
            self.work.checkpoint()?;
            match edit {
                Edit::Add {
                    sources,
                    into,
                    moving,
                } => {
                    for source in sources {
                        if let Some(top) = self.staged_copy(&source, &into, moving)? {
                            staged.push(top);
                        }
                    }
                }
                Edit::NewFolder(inner) if !self.is_folder_node(parent_of(&inner)) => {
                    self.not_a_folder(&self.archive.join(&inner), parent_of(&inner));
                }
                Edit::NewFolder(inner) => {
                    let parent = parent_of(&inner).to_string();
                    let made = self.staged_folder(&parent).and_then(|folder| {
                        let name = self.free_name(&folder, &parent, OsStr::new(name_of(&inner)))?;
                        rustix::fs::mkdirat(&folder, &name, Mode::from_raw_mode(0o755))?;
                        Ok(joined(&parent, &name.to_string_lossy()))
                    });
                    match made {
                        Ok(inner) => staged.push(Staged {
                            inner,
                            source: None,
                        }),
                        Err(error) => self.work.noted(&self.archive, Err(error))?,
                    }
                }
                Edit::Remove(_) | Edit::Rename { .. } => {}
            }
            self.work.progress.add_item();
        }
        Ok(staged)
    }

    fn is_folder_node(&self, inner: &str) -> bool {
        inner.is_empty()
            || self
                .index
                .node(inner)
                .is_some_and(|node| node.kind == NodeKind::Folder)
    }

    fn not_a_folder(&self, item: &Path, inner: &str) {
        self.work.problem(
            item,
            ProblemCode::Gone,
            format!("{inner} isn't a folder in the archive"),
        );
    }

    fn staged_copy(
        &mut self,
        source: &Path,
        into: &str,
        moving: bool,
    ) -> Result<Option<Staged>, Halt> {
        if !self.is_folder_node(into) {
            self.not_a_folder(source, into);
            return Ok(None);
        }
        let (parent, name) = match Folder::holding(source) {
            Ok(found) => found,
            Err(error) => return self.work.noted(source, Err(error.into())).map(|()| None),
        };
        let target = match self.staged_folder(into) {
            Ok(target) => target,
            Err(error) => return self.work.noted(source, Err(error)).map(|()| None),
        };
        let landing = Landing::new(&target, Building::Shared, Some(ClashAnswer::KeepBoth));
        if moving {
            self.went_in.record(source);
        }
        let problems = self.work.problem_count();
        self.copier.copy_item(&parent, &name, landing)?;
        let whole = self.work.problem_count() == problems;
        let landed = std::mem::take(&mut self.copier.landed);
        Ok(landed
            .into_iter()
            .find(|landed| landed.folder == target.path)
            .and_then(|landed| {
                let name = landed.now_at.file_name()?.to_str()?.to_string();
                Some(Staged {
                    inner: joined(into, &name),
                    source: Some(Source {
                        path: source.to_path_buf(),
                        moving,
                        whole,
                    }),
                })
            }))
    }

    fn free_name(
        &self,
        staged: &Folder,
        parent: &str,
        wanted: &OsStr,
    ) -> Result<OsString, ItemError> {
        let mut number = 1;
        loop {
            let name = if number == 1 {
                wanted.to_os_string()
            } else {
                placing::numbered(wanted, number)
            };
            let inner = joined(parent, &name.to_string_lossy());
            if self.index.node(&inner).is_none() && staged.stat_of(&name).is_err() {
                return Ok(name);
            }
            number += 1;
        }
    }

    fn answered(
        &mut self,
        tool: Tool,
        staged: Vec<Staged>,
        removes: &mut Vec<String>,
    ) -> Result<Vec<Staged>, Halt> {
        let mut clashes = Vec::new();
        for top in &staged {
            if let Some(source) = &top.source {
                self.clashes_of(&top.inner, &source.path, &mut clashes);
            }
        }
        let shown: Vec<Clash> = clashes.iter().map(|(clash, _)| clash.clone()).collect();
        let answers = self.work.answers_to(&self.archive, &shown, Clash::clone)?;
        let mut tops = staged;
        for (clash, inner) in clashes {
            let Reason::Exists(target) = &clash.reason else {
                continue;
            };
            let answer = answers
                .for_existing(&target.path)
                .unwrap_or(ClashAnswer::KeepBoth);
            let outcome = self.settled(&clash, &inner, answer, tool);
            match outcome {
                Ok(Settled::Kept) => {
                    if matches!(tool, Tool::Tar(_)) {
                        removes.push(inner);
                    }
                }
                Ok(Settled::Dropped) => {
                    tops.retain(|top| top.inner != inner);
                    self.went_in.held_back(&clash.source.path);
                }
                Ok(Settled::Renamed(renamed)) => {
                    for top in &mut tops {
                        if top.inner == inner {
                            top.inner.clone_from(&renamed);
                        }
                    }
                }
                Err(error) => {
                    self.work.noted(&clash.source.path, Err(error))?;
                    self.went_in.held_back(&clash.source.path);
                }
            }
        }
        Ok(tops)
    }

    fn clashes_of(&self, inner: &str, source: &Path, found: &mut Vec<(Clash, String)>) {
        let Some(existing) = self.index.node(inner) else {
            return;
        };
        let Ok(staged) = self.staged_folder(parent_of(inner)) else {
            return;
        };
        let name = OsStr::new(name_of(inner));
        let Ok(stat) = staged.stat_of(name) else {
            return;
        };
        if existing.kind == NodeKind::Folder && walking::is_folder(&stat) {
            let Ok(children) = staged.child(name).and_then(|folder| folder.names()) else {
                return;
            };
            for child in children {
                let inner = joined(inner, &child.to_string_lossy());
                self.clashes_of(&inner, &source.join(&child), found);
            }
            return;
        }
        let target = Side {
            path: self.archive.join(inner),
            kind: match existing.kind {
                NodeKind::Folder => "folder",
                NodeKind::File => "file",
                NodeKind::Link => "link",
                NodeKind::Other => "special",
            },
            size: existing.size.unwrap_or(0),
            modified: i64::try_from(existing.modified_ms / 1000).unwrap_or(0),
        };
        let clash = Clash {
            name: inner.to_string(),
            source: Side::of(source.to_path_buf(), &stat),
            reason: Reason::Exists(target),
        };
        found.push((clash, inner.to_string()));
    }

    fn settled(
        &self,
        clash: &Clash,
        inner: &str,
        answer: ClashAnswer,
        tool: Tool,
    ) -> Result<Settled, ItemError> {
        let parent = parent_of(inner);
        let staged = self.staged_folder(parent)?;
        let name = OsStr::new(name_of(inner));
        match answer {
            ClashAnswer::Skip => {
                removing::remove_tree(&staged, name, None)?;
                Ok(Settled::Dropped)
            }
            ClashAnswer::Replace if clash.replaceable() && self.matched_by(tool, inner) => {
                Ok(Settled::Kept)
            }
            ClashAnswer::Replace | ClashAnswer::KeepBoth => {
                let free = self.free_name(&staged, parent, name)?;
                rustix::fs::renameat_with(&staged, name, &staged, &free, RenameFlags::NOREPLACE)?;
                let free = free.to_string_lossy();
                if answer == ClashAnswer::Replace && clash.replaceable() {
                    self.kept_beside(inner, &free);
                }
                Ok(Settled::Renamed(joined(parent, &free)))
            }
        }
    }

    fn matched_by(&self, tool: Tool, inner: &str) -> bool {
        self.index
            .spelling_under(inner)
            .is_some_and(|spelling| tool.matches_names(spelling))
    }

    fn edits_by_name(&self, tool: Tool, changes: &mut Changes) {
        for edit in &self.work.request.edits {
            match edit {
                Edit::Remove(names) => {
                    for name in names {
                        if self.index.node(name).is_none() {
                            self.gone(name);
                        } else if !self.matched_by(tool, name) {
                            self.unmatched(name);
                        } else {
                            changes.removes.push(name.clone());
                        }
                    }
                }
                Edit::Rename { from, to } if from == to => {
                    if self.index.node(from).is_none() {
                        self.gone(from);
                    }
                }
                Edit::Rename { from, to } => {
                    if self.index.node(from).is_none() {
                        self.gone(from);
                    } else if !self.matched_by(tool, from) {
                        self.unmatched(from);
                    } else if self.index.node(to).is_some() {
                        self.work.problem(
                            &self.archive.join(to),
                            ProblemCode::Exists,
                            format!("{} is already there", name_of(to)),
                        );
                    } else {
                        changes.renames.push((from.clone(), to.clone()));
                    }
                }
                Edit::Add { .. } | Edit::NewFolder(_) => {}
            }
        }
    }

    fn gone(&self, inner: &str) {
        self.work.problem(
            &self.archive.join(inner),
            ProblemCode::Gone,
            "It isn't in the archive any more".into(),
        );
    }

    fn unmatched(&self, inner: &str) {
        self.work.problem(
            &self.archive.join(inner),
            ProblemCode::Failed,
            "Its name is stored in a way the archive tools can't match, so it was left as it was"
                .into(),
        );
    }

    fn kept_beside(&self, inner: &str, added_as: &str) {
        self.work.problem(
            &self.archive.join(inner),
            ProblemCode::Failed,
            format!(
                "Its name is stored in a way the archive tools can't match, so it was kept and the new one was added as {added_as}"
            ),
        );
    }

    fn call(&self, op: &str, args: Value) -> Option<Call> {
        match called(&self.runtime, op, args, LINGERS_AFTER_A_CALL) {
            Ok(call) => Some(call),
            Err(error) => {
                self.refuse(ProblemCode::Failed, &error.to_string());
                None
            }
        }
    }

    fn listed(&mut self) -> Result<bool, Halt> {
        let mut asked = false;
        loop {
            let args = json!({"archive": wire_path(&self.archive), "password": self.password});
            let Some(call) = self.call("archives.list", args) else {
                return Ok(false);
            };
            let mut index = Index::new("");
            let outcome = answer_of(self.work, &self.runtime, call, |note| {
                if index.format.is_empty() {
                    index.format = note.format;
                }
                index.add_all(&note.entries);
            })?;
            match outcome {
                Ok(done) => {
                    index.tool = Tool::listed_in(&done);
                    self.header_encrypted = done["header_encrypted"].as_bool().unwrap_or(false);
                    self.index = index;
                    if asked {
                        self.work.password_taken();
                    }
                    return Ok(true);
                }
                Err(failure) if failure.code == "encrypted" => {
                    if !self.asked()? {
                        return Ok(false);
                    }
                    asked = true;
                }
                Err(failure) => {
                    self.refuse(ProblemCode::Unreadable, &failure.msg);
                    return Ok(false);
                }
            }
        }
    }

    fn asked(&mut self) -> Result<bool, Halt> {
        self.password = self.work.password(&self.archive)?;
        if self.password.is_none() {
            self.refuse(ProblemCode::Encrypted, "It needs its password");
        }
        Ok(self.password.is_some())
    }

    fn unlocked(&mut self, tool: Tool, changes: &Changes) -> Result<bool, Halt> {
        let repacks = self.index.format.contains(SEVEN_ZIP_FORMAT) || !changes.adds.is_empty();
        if tool != Tool::SevenZip || !self.index.encrypted || !repacks || self.header_encrypted {
            return Ok(true);
        }
        let Some(entry) = self.index.smallest_encrypted() else {
            return Ok(true);
        };
        loop {
            if self.password.is_none() && !self.asked()? {
                return Ok(false);
            }
            let checked = self
                .work_folder
                .as_ref()
                .map(|folder| folder.path.join(CHECKED));
            let Some(checked) = checked else {
                return Ok(false);
            };
            if std::fs::create_dir(&checked).is_err() && !checked.is_dir() {
                return Ok(false);
            }
            let args = json!({
                "archive": wire_path(&self.archive),
                "into": wire_path(&checked),
                "picks": [entry],
                "strip": parent_of(&entry),
                "limit": bomb_limit(self.print.size()),
                "password": self.password,
            });
            let Some(call) = self.call("archives.extract", args) else {
                return Ok(false);
            };
            match answer_of(self.work, &self.runtime, call, |_| {})? {
                Ok(_) => {
                    self.work.password_taken();
                    return Ok(true);
                }
                Err(failure) if failure.code == "encrypted" => self.password = None,
                Err(failure) if failure.code == "no_space" => return Err(Halt::NoSpace),
                Err(failure) => {
                    self.refuse(ProblemCode::Unreadable, &failure.msg);
                    return Ok(false);
                }
            }
        }
    }

    fn rebuilt(&self, plan: &Plan, adding: u64, rewriting: u64) -> Result<bool, Halt> {
        let Some(work_folder) = self.work_folder.as_ref() else {
            return Ok(false);
        };
        let args = rebuild::wire_args(&self.archive, &work_folder.path, plan);
        let Some(call) = self.call("archives.rebuild", args) else {
            return Ok(false);
        };
        let progress = &self.work.progress;
        let outcome = answer_of(self.work, &self.runtime, call, |note| {
            let bytes = adding + note.share_of(rewriting);
            progress.settle(Totals { items: 0, bytes });
        })?;
        match outcome {
            Ok(_) => Ok(true),
            Err(failure) if failure.code == "no_space" => Err(Halt::NoSpace),
            Err(failure) => {
                let code = match failure.code.as_str() {
                    "changed" => ProblemCode::Changed,
                    "encrypted" => ProblemCode::Encrypted,
                    "missing" => ProblemCode::Missing,
                    _ => ProblemCode::Failed,
                };
                self.refuse(code, &failure.msg);
                Ok(false)
            }
        }
    }

    fn swapped_in(&self) -> Result<bool, Halt> {
        match self.exchanged() {
            Ok(swapped) => Ok(swapped),
            Err(error) => self.work.noted(&self.archive, Err(error)).map(|()| false),
        }
    }

    fn exchanged(&self) -> Result<bool, ItemError> {
        let work_folder = self.work_folder()?;
        let output = self.name.as_os_str();
        let built = File::options()
            .read(true)
            .custom_flags(OFlags::NOFOLLOW.bits().cast_signed())
            .open(work_folder.path_of(output))?;
        let old = File::options()
            .read(true)
            .custom_flags(OFlags::NOFOLLOW.bits().cast_signed())
            .open(&self.archive)?;
        let old_stat = rustix::fs::fstat(&old)?;
        metadata::copy_metadata(old.as_fd(), &old_stat, built.as_fd())?;
        built.sync_all()?;
        drop((built, old));
        let way = Way {
            from: work_folder,
            name: output,
            into: &self.folder,
            target: &self.name,
        };
        let swap = match self.copier.placer.swapped(self.work, way) {
            Ok(swap) => swap,
            Err(Unswapped::Refused(error)) => return Err(error.into()),
            Err(Unswapped::Stranded) => return Ok(false),
        };
        if !swap.old_one().is_ok_and(|old| old.unchanged(&self.print)) {
            let changed = "It changed while it was being rewritten";
            if swap.undone(changed) {
                self.refuse(
                    ProblemCode::Changed,
                    &format!("{changed}, so it was left as it was"),
                );
            }
            return Ok(false);
        }
        if let Err(error) = rustix::fs::fsync(&self.folder) {
            if swap.undone(&format!("The new one couldn't be saved ({error})")) {
                return Err(error.into());
            }
            return Ok(false);
        }
        match swap.settled() {
            Swapped::Trashed(old) => self.work.undoable(Undoable::Trashed(old)),
            Swapped::InPlace => {}
            Swapped::NotReplaced => return Ok(false),
        }
        if let (Some(password), Some(was), Ok(now)) = (
            &self.password,
            self.unlocked_as,
            Fingerprint::read_through_links(&self.archive),
        ) {
            self.work.unlocked.carry_over(was, now, password);
        }
        self.rewritten()?;
        Ok(true)
    }

    fn rewritten(&self) -> Result<(), ItemError> {
        let read = Fingerprint::read(&self.archive);
        let rewritten = LandedAs {
            path: self.archive.clone(),
            print: *read.as_ref().unwrap_or(&self.print),
        };
        self.work
            .settled(&self.archive, self.work.failure_count(), Some(rewritten));
        self.work.undoable(Undoable::Placed {
            now_at: self.archive.clone(),
            came_from: self.archive.clone(),
            print: read?,
            contents: Contents::Unlisted,
            copied_from: None,
        });
        Ok(())
    }

    fn moved_sources_away(&self, added: &[Staged]) {
        let table = MountTable::read();
        for top in added {
            let Some(source) = top.source.as_ref().filter(|source| source.moving) else {
                continue;
            };
            if !source.whole {
                self.work.left_in_both(&source.path);
                continue;
            }
            for (path, fate) in self.went_in.fates(&source.path) {
                match fate {
                    Fate::Trash => self.trashed_source(&path, &table),
                    Fate::Changed => {
                        self.left_here(&path, &io::Error::other("it changed after it went in"));
                    }
                }
            }
        }
    }

    fn trashed_source(&self, source: &Path, table: &MountTable) {
        let trashed = trash::usable_place(source, table)
            .and_then(|usable| trash::trashed(source, &usable).map_err(Untrashable::from));
        match trashed {
            Ok(trashed) => self.work.undoable(Undoable::Trashed(trashed)),
            Err(error) => self.left_here(source, &error),
        }
    }

    fn left_here(&self, source: &Path, why: &impl Display) {
        self.work.problem(
            source,
            ProblemCode::LeftInBoth,
            format!("It went into the archive but stays here too: {why}"),
        );
    }
}

#[must_use]
pub(super) fn rewritten_bytes(tool: Tool, archive: u64, adding: u64) -> u64 {
    let rebuilt = archive + adding;
    match tool {
        Tool::SevenZip => archive + rebuilt,
        Tool::Tar(_) => rebuilt,
    }
}

enum Settled {
    Kept,
    Dropped,
    Renamed(String),
}
