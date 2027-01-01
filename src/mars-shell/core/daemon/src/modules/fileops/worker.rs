use std::borrow::Cow;
use std::path::{Path, PathBuf};

use super::super::files::trash::MountTable;
use super::super::trash::lookup;
use super::archive_editing;
use super::changing_modes;
use super::clash_list::{self, Clash};
use super::compressing;
use super::extracting;
use super::job::{Halt, ItemError, JobKind, LandedAs, Phase, ProblemCode};
use super::mounts::MountKind;
use super::plan::{self, Plan};
use super::progress::Totals;
use super::purging;
use super::removing;
use super::renaming;
use super::restoring;
use super::tree_copy::{Building, Copier, Landed, Landing};
use super::tree_move::{self, LateWalk};
use super::undo::Undoable;
use super::undoing;
use super::walking::{self, Folder, Identity};
use super::work::{End, Work};

pub(super) fn run(work: &Work) {
    let _ends_even_on_panic = EndsOnPanic(work);
    work.begin_journal();
    let outcome = match work.request.kind {
        JobKind::Trash => counted(work).and_then(|()| removing::trash_all(work)),
        JobKind::Delete => counted(work).and_then(|()| removing::delete_all(work)),
        JobKind::Restore => work.with_mount_table(|table| {
            restoring::restore_all(work, |trash| lookup::known(table, trash))
        }),
        JobKind::Purge => {
            let table = MountTable::read();
            purging::purge_all(work, |trash| lookup::known(&table, trash))
        }
        JobKind::Empty => purging::empty(work),
        JobKind::Permissions => counted(work).and_then(|()| changing_modes::change_all(work)),
        JobKind::Copy | JobKind::Move | JobKind::Duplicate | JobKind::Link => placed_all(work),
        JobKind::Extract => extracting::extract_all(work),
        JobKind::Compress => compressing::compress_all(work),
        JobKind::ArchiveEdit => archive_editing::edit_all(work),
        JobKind::Rename => renaming::rename_all(work),
        JobKind::Undo => work
            .undoing
            .as_deref()
            .map_or(Ok(()), |plan| undoing::undo_all(work, plan)),
    };
    work.progress.clear_arriving();
    work.end_journal();
    work.end(match outcome {
        Ok(()) => End::Done,
        Err(halt) => End::Halted(halt),
    });
}

struct EndsOnPanic<'work>(&'work Work);

impl Drop for EndsOnPanic<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        let work = self.0;
        let request = &work.request;
        let place = request
            .into
            .as_deref()
            .or(request.sources.first().map(PathBuf::as_path));
        work.problem(
            place.unwrap_or(Path::new("/")),
            ProblemCode::Failed,
            "The job stopped on an internal error; what it finished stays in place".into(),
        );
        work.end(End::Halted(Halt::Canceled));
    }
}

fn counted(work: &Work) -> Result<(), Halt> {
    work.enter(Phase::Scanning);
    let plan = plan::scanned(work, None)?;
    work.progress.set_totals(plan.totals());
    work.enter(Phase::Running);
    Ok(())
}

fn placed_all(work: &Work) -> Result<(), Halt> {
    work.enter(Phase::Scanning);
    let into = match &work.request.into {
        Some(path) => match Folder::open(path) {
            Ok(into) => Some(into),
            Err(error) => {
                return work.noted(path, Err(ItemError::from(error)));
            }
        },
        None => None,
    };
    let plan = plan::scanned(work, into.as_ref())?;
    work.progress.set_totals(plan.totals());
    let about = work.request.into.as_deref().unwrap_or(Path::new("/"));
    let answers = work.answers_to(about, &plan.clashes, Clash::clone)?;
    let replaced = clash_list::replaced_targets(&plan.clashes, &answers);
    work.enter(Phase::Running);
    let target_place = work
        .request
        .into
        .as_deref()
        .or_else(|| {
            work.request
                .sources
                .first()
                .and_then(|source| source.parent())
        })
        .unwrap_or(Path::new("/"));
    let mut copier = Copier::new(work, MountKind::of(target_place));
    if work.request.kind != JobKind::Move {
        copier.list_contents_where_no_trash(target_place);
    }
    copier.answers = Cow::Owned(answers);
    work.info_ahead.expect(replaced);
    copier.fat = plan.fat;
    let placed = every_item(&mut copier, into.as_ref(), &plan)
        .and_then(|()| flushed(&copier, into.as_ref()));
    work.info_ahead.let_go();
    let cleaned = copier.placer.clean_up();
    work.noted(target_place, cleaned)?;
    placed
}

fn every_item(copier: &mut Copier<'_>, into: Option<&Folder>, plan: &Plan) -> Result<(), Halt> {
    let work = copier.work;
    let mut finished = Totals::default();
    for (source, measure) in work.request.sources.iter().zip(&plan.per_item) {
        work.checkpoint()?;
        work.progress.set_current(removing::name_text(source));
        announce_arrival(work, source, into, measure.totals().bytes);
        copier.late_walk = LateWalk::for_item(*measure);
        copier.scanned_entries = usize::try_from(measure.totals().items).unwrap_or_default();
        let failures = work.failure_count();
        let outcome = one_item(copier, source, into);
        work.progress.clear_arriving();
        let landed = keep_undoable(copier, source, into);
        outcome?;
        work.settled(source, failures, landed);
        finished = finished + measure.totals() + std::mem::take(&mut copier.walked_late);
        work.progress.settle(finished);
    }
    Ok(())
}

fn announce_arrival(work: &Work, source: &Path, into: Option<&Folder>, total: u64) {
    let (Some(into), Some(name)) = (into, source.file_name()) else {
        return;
    };
    if !matches!(work.request.kind, JobKind::Copy | JobKind::Move) {
        return;
    }
    let Ok(source_stat) = rustix::fs::lstat(source) else {
        return;
    };
    if work.request.kind == JobKind::Move && plan::stays_on_device(&source_stat, into) {
        return;
    }
    let merging = match into.stat_of(name) {
        Err(_) => false,
        Ok(existing) if walking::is_folder(&existing) && walking::is_folder(&source_stat) => true,
        Ok(_) => return,
    };
    let Some(name) = name.to_str() else {
        return;
    };
    work.progress
        .set_arriving(into.path.clone(), name.to_string(), merging, total);
}

fn keep_undoable(
    copier: &mut Copier<'_>,
    source: &Path,
    into: Option<&Folder>,
) -> Option<LandedAs> {
    let landed = std::mem::take(&mut copier.landed);
    let request = &copier.work.request;
    let mut top_landed = request.landed_as(source).cloned();
    let from = source.parent()?;
    let top = into.map_or(from, |into| into.path.as_path());
    for Landed {
        folder,
        name,
        now_at,
        print,
        contents,
        copied_from,
    } in landed
    {
        let Ok(inside) = folder.strip_prefix(top) else {
            continue;
        };
        if inside.as_os_str().is_empty() && finishes_in_place(request.kind) {
            top_landed = Some(LandedAs {
                path: now_at.clone(),
                print,
            });
        }
        copier.work.undoable(Undoable::Placed {
            now_at,
            came_from: from.join(inside).join(name),
            print,
            contents,
            copied_from,
        });
    }
    top_landed
}

fn finishes_in_place(kind: JobKind) -> bool {
    matches!(kind, JobKind::Copy | JobKind::Duplicate)
}

fn one_item(copier: &mut Copier<'_>, source: &Path, into: Option<&Folder>) -> Result<(), Halt> {
    let work = copier.work;
    let (parent, name) = match Folder::holding(source) {
        Ok(found) => found,
        Err(error) => return work.noted(source, Err(ItemError::from(error))),
    };
    if work.request.retrying && parent.lacks(&name) {
        return Ok(());
    }
    if let Some(landed) = work.request.landed_as(source)
        && finishes_in_place(work.request.kind)
    {
        return copier.finish_into(&parent, &name, landed);
    }
    match (work.request.kind, into) {
        (JobKind::Duplicate, _) => copier.copy_item(
            &parent,
            &name,
            Landing::new(&parent, Building::Beside, None),
        ),
        (JobKind::Copy, Some(into)) => {
            let building = if same_entry(&parent, &name, into) {
                Building::Beside
            } else {
                Building::Shared
            };
            copier.copy_item(&parent, &name, Landing::new(into, building, None))
        }
        (JobKind::Move, Some(into)) => tree_move::move_item(copier, &parent, &name, into),
        (JobKind::Link, Some(into)) => copier.link_item(source, into),
        _ => Ok(()),
    }
}

fn same_entry(parent: &Folder, name: &std::ffi::OsStr, into: &Folder) -> bool {
    match (parent.stat_of(name), into.stat_of(name)) {
        (Ok(ours), Ok(theirs)) => Identity::of(&ours) == Identity::of(&theirs),
        _ => false,
    }
}

pub(super) fn flushed(copier: &Copier<'_>, into: Option<&Folder>) -> Result<(), Halt> {
    let Some(into) = into.filter(|_| copier.target.needs_flush()) else {
        return Ok(());
    };
    copier.work.enter(Phase::Flushing);
    let synced = rustix::fs::syncfs(into).map_err(ItemError::from);
    copier.work.noted(&into.path, synced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::fileops::tests::{request, work};
    use crate::modules::fileops::work::Note;

    #[test]
    fn a_job_thread_that_panics_still_ends_its_job() {
        let (work, mut noted, _owner) = work(request(JobKind::Copy, &[], None), None);

        let running = std::thread::spawn(move || {
            let _ends_even_on_panic = EndsOnPanic(&work);
            panic!("a bug inside the job");
        });

        assert!(running.join().is_err());
        let mut notes = Vec::new();
        while let Ok((_, note)) = noted.try_recv() {
            notes.push(note);
        }
        assert!(
            matches!(
                notes.as_slice(),
                [Note::Problem(problem), Note::Ended(End::Halted(Halt::Canceled))]
                    if problem.code == ProblemCode::Failed
            ),
            "{notes:?}"
        );
    }
}
