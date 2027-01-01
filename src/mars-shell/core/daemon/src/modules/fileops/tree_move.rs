use std::ffi::OsStr;
use std::path::Path;

use rustix::fs::{AtFlags, RenameFlags};
use rustix::io::Errno;

use super::super::props::permissions::Before;
use super::copied::{Copied, Leftover, Source};
use super::durable::Durable;
use super::job::{ClashAnswer, Halt, ItemError, JobKind, ProblemCode};
use super::placing::{Swapped, Way};
use super::plan::{self, Measure};
use super::tree_copy::{Building, Copier, Landing};
use super::undo::{MergedFolder, Undoable};
use super::walking::{self, Folder, Identity};
use crate::util::fingerprint::Fingerprint;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LateWalk {
    Off,
    InPlaceOfTop,
    Inside,
}

impl LateWalk {
    #[must_use]
    pub(super) fn for_item(measure: Measure) -> LateWalk {
        match measure {
            Measure::TopOnly => LateWalk::InPlaceOfTop,
            Measure::Walked(_) => LateWalk::Off,
        }
    }
}

pub(super) fn move_item(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
) -> Result<(), Halt> {
    let moved = moved_entry(copier, from, name, into);
    copier.work.noted(&from.path_of(name), moved)
}

fn moved_entry(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
) -> Result<(), ItemError> {
    copier.work.checkpoint()?;
    if let Some(earlier) = copier.landed_earlier(&from.path_of(name))
        && (!earlier.print.is_folder() || source_comes_back_on_a_retry(copier))
    {
        return copier.finished_earlier(from, name, earlier).map(drop);
    }
    let listing = copier.listed_before_landing(from, name);
    let Err(error) = renamed_without_replacing(copier, from, name, into) else {
        copier.note_landed(into, name, name, listing);
        return Ok(());
    };
    copier.not_landed(&listing);
    match error {
        Errno::EXIST => moved_onto_existing(copier, from, name, into),
        Errno::XDEV => moved_across(copier, from, name, into),
        error => Err(error.into()),
    }
}

fn renamed_without_replacing(
    copier: &Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
) -> Result<(), Errno> {
    match rustix::fs::renameat_with(from, name, into, name, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP)
            if copier.target.may_check_then_rename() =>
        {
            if into.stat_of(name).is_ok() {
                return Err(Errno::EXIST);
            }
            rustix::fs::renameat(from, name, into, name)
        }
        renamed => renamed,
    }
}

fn moved_onto_existing(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
) -> Result<(), ItemError> {
    let ours = from.stat_of(name)?;
    let theirs = into.stat_of(name)?;
    if Identity::of(&ours) == Identity::of(&theirs) {
        if !same_folder(from, into)? {
            copier.work.left_in_both(&from.path_of(name));
        }
        return Ok(());
    }
    let ours_is_folder = walking::is_folder(&ours);
    let theirs_is_folder = walking::is_folder(&theirs);
    if ours_is_folder && theirs_is_folder {
        return merged(copier, from, name, into);
    }
    match copier.answers.for_existing(&into.path_of(name)) {
        Some(ClashAnswer::Skip) => {
            copier.skips += 1;
            Ok(())
        }
        Some(ClashAnswer::Replace) if !ours_is_folder && !theirs_is_folder => {
            replaced(copier, from, name, into)
        }
        late => kept_both(copier, from, name, into, late),
    }
}

fn same_folder(from: &Folder, into: &Folder) -> Result<bool, Errno> {
    Ok(Identity::of(&from.stat()?) == Identity::of(&into.stat()?))
}

fn merged(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
) -> Result<(), ItemError> {
    let source = from.child(name)?;
    let target = into.child(name)?;
    let emptied = MergedFolder {
        path: source.path.clone(),
        before: Before::of(&source.stat()?),
    };
    if copier.late_walk == LateWalk::InPlaceOfTop {
        copier.late_walk = LateWalk::Inside;
    }
    for child in source.names()? {
        move_item(copier, &source, &child, &target)?;
    }
    match rustix::fs::unlinkat(from, name, AtFlags::REMOVEDIR) {
        Ok(()) => {
            note_emptied(copier, emptied);
            Ok(())
        }
        Err(Errno::NOTEMPTY) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn note_emptied(copier: &Copier<'_>, folder: MergedFolder) {
    if copier.work.request.kind == JobKind::Move {
        copier.work.undoable(Undoable::Emptied(folder));
    }
}

fn replaced(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
) -> Result<(), ItemError> {
    let way = Way {
        from,
        name,
        into,
        target: name,
    };
    let listing = copier.listed_before_landing(from, name);
    match copier.placer.replaced_by(copier.work, way)? {
        Swapped::Trashed(old) => copier.work.undoable(Undoable::Trashed(old)),
        Swapped::InPlace => {}
        Swapped::NotReplaced => {
            copier.not_landed(&listing);
            copier.skips += 1;
            return Ok(());
        }
    }
    copier.note_landed(into, name, name, listing);
    clash_settled(copier, from, name, &into.path_of(name));
    Ok(())
}

fn clash_settled(copier: &Copier<'_>, from: &Folder, name: &OsStr, now_at: &Path) {
    if source_comes_back_on_a_retry(copier) {
        copier.note_clash_settled(from.path_of(name), now_at);
    }
}

fn source_comes_back_on_a_retry(copier: &Copier<'_>) -> bool {
    copier.work.request.kind == JobKind::Extract
}

fn kept_both(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
    answer: Option<ClashAnswer>,
) -> Result<(), ItemError> {
    let listing = copier.listed_before_landing(from, name);
    let kept = copier.placer.kept_both(from, name, into, name)?;
    copier.note_landed(into, name, &kept, listing);
    clash_settled(copier, from, name, &into.path_of(&kept));
    if answer.is_none() {
        copier.work.problem(
            &into.path_of(name),
            ProblemCode::KeptBoth,
            format!(
                "Another file took this name meanwhile; kept both as {}",
                kept.to_string_lossy()
            ),
        );
    }
    Ok(())
}

fn moved_across(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
) -> Result<(), ItemError> {
    let placed_before = copier.landed.len();
    copier.durable = Some(Durable::default());
    let matched = copier
        .work
        .with_mount_table(|table| Source::on(table, from.path()));
    let source = from.path_of(name);
    let scanned_entries = match copier.late_walk {
        LateWalk::Off => std::mem::take(&mut copier.scanned_entries),
        late => walked_late(copier, from, name, late)?,
    };
    copier.copied = Some(Copied::new(matched, &source, scanned_entries));
    let copying = copier.copy_entry(from, name, Landing::new(into, Building::Shared, None));
    let durable = copier.durable.take().unwrap_or_default();
    let mut copied = copier
        .copied
        .take()
        .expect("the record set above lasts through the copy");
    copying?;
    if let Err(error) = durable.finish(into) {
        copier.work.left_in_both(&source);
        return Err(error.into());
    }
    let merged = copied.merged_taken();
    let removed = copied.remove_from(from, name, copier.work);
    for folder in merged {
        if Fingerprint::read(&folder.path).is_err() {
            note_emptied(copier, folder);
        }
    }
    let leftover = removed.inspect_err(|_| copier.work.left_in_both(&source))?;
    let placed_but_kept = leftover == Leftover::Untouched && copier.landed.len() != placed_before;
    if leftover == Leftover::Stayed || placed_but_kept {
        copier.work.left_in_both(&source);
    }
    Ok(())
}

fn walked_late(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    late: LateWalk,
) -> Result<usize, Halt> {
    let walked = plan::item_totals(copier.work, from, name)?;
    let more = match late {
        LateWalk::InPlaceOfTop => walked.less(Measure::TopOnly.totals()),
        LateWalk::Off | LateWalk::Inside => walked,
    };
    copier.work.progress.add_to_totals(more);
    copier.walked_late = copier.walked_late + more;
    Ok(usize::try_from(walked.items).unwrap_or_default())
}
