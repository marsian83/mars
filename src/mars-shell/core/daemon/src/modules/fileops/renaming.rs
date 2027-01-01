use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::super::files::renaming::{PlannedRename, Refusal, Revision, ShownPlans};
use super::commands;
use super::folder_renames::{Direction, FolderRenames, Step};
use super::job::{Halt, JobKind, Phase, Request};
use super::plan;
use super::progress::Totals;
use super::undo::{UndoPlan, Undoable};
use super::work::Work;
use crate::args;
use crate::mailbox::CmdError;

const NOT_SHOWN: &str = "These names changed since they were shown; check them and rename again";

pub(super) fn request(args: &Value, plans: &ShownPlans) -> Result<Request, CmdError> {
    let preview = args::text(args, "preview")?;
    let revision = args["revision"]
        .as_u64()
        .map(Revision)
        .ok_or_else(|| CmdError::bad_request("revision: the shown revision".into()))?;
    let shown = plans
        .shown(preview, revision)
        .ok_or_else(|| CmdError::bad_request(NOT_SHOWN.into()))?;
    let renames = shown.renames.map_err(|refusal| refused(&refusal))?;
    Ok(Request {
        kind: JobKind::Rename,
        sources: shown.chosen,
        into: None,
        window: commands::window(args)?,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: Some(renames),
        reveal: false,
    })
}

pub(super) fn admitted(request: &Request) -> Result<(), CmdError> {
    let folders: HashSet<&Path> = request
        .renaming
        .iter()
        .flatten()
        .filter_map(|rename| rename.from.parent())
        .collect();
    for folder in folders {
        plan::writable(folder)?;
    }
    Ok(())
}

fn refused(refusal: &Refusal) -> CmdError {
    match refusal {
        Refusal::InsideAnArchive => CmdError::new("read_only", refusal.to_string()),
        Refusal::BadPattern(_) | Refusal::TooMany | Refusal::BadNames { .. } => {
            CmdError::bad_request(refusal.to_string())
        }
    }
}

pub(super) fn rename_all(work: &Work) -> Result<(), Halt> {
    let Some(renames) = &work.request.renaming else {
        return Ok(());
    };
    work.enter(Phase::Scanning);
    work.progress.set_totals(counted(renames.len()));
    work.enter(Phase::Running);
    let mut groups = by_folder(renames.iter().filter_map(forward_step));
    groups.sort_by_key(|(folder, _)| Reverse(folder.components().count()));
    for (folder, steps) in groups {
        FolderRenames::run(work, &folder, steps, Direction::Forward)?;
    }
    Ok(())
}

pub(super) fn renamed_back(work: &Work, plan: &UndoPlan) -> Result<(), Halt> {
    work.enter(Phase::Running);
    work.progress.set_totals(counted(plan.items.len()));
    let mut groups = by_folder(plan.items.iter().rev().filter_map(back_step));
    groups.sort_by_key(|(folder, _)| folder.components().count());
    for (folder, steps) in groups {
        FolderRenames::run(work, &folder, steps, Direction::Back)?;
    }
    Ok(())
}

fn counted(items: usize) -> Totals {
    Totals {
        items: u64::try_from(items).unwrap_or(u64::MAX),
        bytes: 0,
    }
}

fn forward_step(rename: &PlannedRename) -> Option<(PathBuf, Step)> {
    let folder = rename.from.parent()?;
    let step = Step {
        original: rename.from.file_name()?.to_os_string(),
        to: rename.to.clone(),
        expected: None,
    };
    Some((folder.to_path_buf(), step))
}

fn back_step(item: &Undoable) -> Option<(PathBuf, Step)> {
    let Undoable::Placed {
        now_at,
        came_from,
        print,
        ..
    } = item
    else {
        return None;
    };
    let step = Step {
        original: now_at.file_name()?.to_os_string(),
        to: came_from.file_name()?.to_os_string(),
        expected: Some(*print),
    };
    Some((now_at.parent()?.to_path_buf(), step))
}

fn by_folder(steps: impl Iterator<Item = (PathBuf, Step)>) -> Vec<(PathBuf, Vec<Step>)> {
    let mut groups: Vec<(PathBuf, Vec<Step>)> = Vec::new();
    let mut group_of: HashMap<PathBuf, usize> = HashMap::new();
    for (folder, step) in steps {
        let at = *group_of.entry(folder.clone()).or_insert_with(|| {
            groups.push((folder, Vec::new()));
            groups.len() - 1
        });
        groups[at].1.push(step);
    }
    groups
}
