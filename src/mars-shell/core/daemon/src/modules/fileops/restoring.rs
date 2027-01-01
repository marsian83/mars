use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, Mode};
use rustix::io::Errno;

use super::super::trash::lookup::KnownTrash;
use super::clash_list::{Answers, Clash};
use super::copied::{Copied, Leftover, Source};
use super::job::{ClashAnswer, Halt, ItemError, Phase, ProblemCode};
use super::mounts::MountKind;
use super::placing::{Swapped, Way};
use super::plan;
use super::progress::Totals;
use super::removing;
use super::trashed::{OpenTrash, OpenTrashes, Refusal, TrashedItem};
use super::tree_copy::{Building, Copier, Landing};
use super::tree_move;
use super::walking::{self, Folder, Missing};
use super::work::Work;

const STAGING_FOLDER: u32 = 0o700;

struct Restorable<'job> {
    item: &'job TrashedItem,
    trash: &'job OpenTrash,
    original: PathBuf,
    target_folder: PathBuf,
    target_name: OsString,
}

impl Restorable<'_> {
    fn name(&self) -> &OsStr {
        &self.item.name
    }

    fn target_name(&self) -> &OsStr {
        &self.target_name
    }

    fn files(&self) -> &Folder {
        &self.trash.folders.files
    }

    fn opened_target(&self, missing: Missing) -> Result<Folder, Unreached> {
        let folder = &self.target_folder;
        let Some(top) = self.trash.known.drive_top() else {
            return opened_at_home(folder, missing).map_err(Unreached::Failed);
        };
        opened_on_drive(top, folder, missing).map_err(|error| match error {
            Errno::LOOP => Unreached::Linked,
            other => Unreached::Failed(other),
        })
    }
}

enum Unreached {
    Linked,
    Failed(Errno),
}

fn opened_on_drive(top: &Path, folder: &Path, missing: Missing) -> Result<Folder, Errno> {
    let below = folder.strip_prefix(top).map_err(|_| Errno::INVAL)?;
    Folder::open(top)?.beneath(below, missing)
}

fn opened_at_home(folder: &Path, missing: Missing) -> Result<Folder, Errno> {
    if missing == Missing::Make {
        fs::create_dir_all(folder)
            .map_err(|error| Errno::from_io_error(&error).unwrap_or(Errno::IO))?;
    }
    Folder::open(folder)
}

fn refused(work: &Work, item: &TrashedItem, refusal: Refusal) {
    work.problem(&item.path(), refusal.code, refusal.msg);
}

fn linked() -> Refusal {
    Refusal {
        code: ProblemCode::Linked,
        msg: "The way back to its folder leaves the drive, so it stays in the Trash".into(),
    }
}

pub(super) fn restore_all(
    work: &Work,
    known: impl Fn(&Path) -> Option<KnownTrash>,
) -> Result<(), Halt> {
    work.enter(Phase::Scanning);
    let trashes = OpenTrashes::of_items(work, known)?;
    let mut ready = Vec::new();
    let mut clashes = Vec::new();
    for item in &work.request.trashed {
        work.checkpoint()?;
        let found = match restorable(work, item, &trashes) {
            Ok(Some(found)) => found,
            Ok(None) => continue,
            Err(refusal) => {
                refused(work, item, refusal);
                continue;
            }
        };
        match clashes_of(work, &found)? {
            Ok(found_clashes) => {
                clashes.extend(found_clashes);
                ready.push(found);
            }
            Err(refusal) => refused(work, item, refusal),
        }
    }
    work.progress.set_totals(Totals {
        items: ready.len() as u64,
        bytes: 0,
    });
    let about = work.request.into.as_deref().unwrap_or(Path::new("/"));
    let answers = work.answers_to(about, &clashes, Clash::clone)?;
    work.enter(Phase::Running);
    for (done, found) in ready.iter().enumerate() {
        work.checkpoint()?;
        work.progress
            .set_current(Some(found.target_name().to_string_lossy().into_owned()));
        restore_one(work, found, &answers)?;
        work.progress.settle(Totals {
            items: done as u64 + 1,
            bytes: 0,
        });
    }
    Ok(())
}

fn restorable<'job>(
    work: &Work,
    item: &'job TrashedItem,
    trashes: &'job OpenTrashes,
) -> Result<Option<Restorable<'job>>, Refusal> {
    let trash = trashes.holding(item)?;
    if work.request.retrying && trash.folders.lost(&item.name) {
        return Ok(None);
    }
    trash.folders.holds(item)?;
    let unknown = || Refusal {
        code: ProblemCode::NoOriginal,
        msg: "Where it came from isn't known; restore it to a folder of your choice".into(),
    };
    let original = trash.known.original_of(&item.name).ok_or_else(unknown)?;
    let (Some(target_folder), Some(target_name)) = (original.parent(), original.file_name()) else {
        return Err(unknown());
    };
    Ok(Some(Restorable {
        item,
        trash,
        target_folder: target_folder.to_path_buf(),
        target_name: target_name.to_os_string(),
        original,
    }))
}

fn clashes_of(work: &Work, found: &Restorable<'_>) -> Result<Result<Vec<Clash>, Refusal>, Halt> {
    let into = match found.opened_target(Missing::Fail) {
        Ok(into) => into,
        Err(Unreached::Linked) => return Ok(Err(linked())),
        Err(Unreached::Failed(_)) => return Ok(Ok(Vec::new())),
    };
    plan::clashes_on_return(
        work,
        found.files(),
        found.name(),
        &into,
        found.target_name(),
    )
    .map(Ok)
}

fn restore_one(work: &Work, found: &Restorable<'_>, answers: &Answers) -> Result<(), Halt> {
    let folders = &found.trash.folders;
    if let Err(refusal) = folders.holds(found.item) {
        refused(work, found.item, refusal);
        return Ok(());
    }
    let into = match found.opened_target(Missing::Make) {
        Ok(into) => into,
        Err(Unreached::Linked) => {
            refused(work, found.item, linked());
            return Ok(());
        }
        Err(Unreached::Failed(error)) => return work.noted(&found.original, Err(error.into())),
    };
    let target = work.with_mount_table(|table| MountKind::within(table, into.path()));
    let mut copier = Copier::new(work, target);
    copier.answers = Cow::Borrowed(answers);
    let back = Way {
        from: found.files(),
        name: found.name(),
        into: &into,
        target: found.target_name(),
    };
    let placed = placed(&mut copier, back);
    let cleaned = copier.placer.clean_up();
    work.noted(&found.original, placed)?;
    work.noted(&found.original, cleaned)?;
    if !folders.lost(found.name()) {
        return Ok(());
    }
    let forgotten = folders.drop_info(found.name()).map_err(ItemError::from);
    work.noted(&found.item.path(), forgotten)
}

fn placed(copier: &mut Copier<'_>, back: Way<'_>) -> Result<(), ItemError> {
    copier.work.checkpoint()?;
    match copier
        .placer
        .renamed(back.from, back.name, back.into, back.target)
    {
        Ok(()) => Ok(()),
        Err(Errno::EXIST) => onto_existing(copier, back),
        Err(Errno::XDEV) => across(copier, back),
        Err(error) => Err(error.into()),
    }
}

fn onto_existing(copier: &mut Copier<'_>, back: Way<'_>) -> Result<(), ItemError> {
    let Way {
        from,
        name,
        into,
        target,
    } = back;
    let ours_is_folder = walking::is_folder(&from.stat_of(name)?);
    let theirs_is_folder = walking::is_folder(&into.stat_of(target)?);
    if ours_is_folder && theirs_is_folder {
        return merged(copier, from, name, &into.child(target)?);
    }
    let answer = copier.answers.for_existing(&into.path_of(target));
    match answer {
        Some(ClashAnswer::Skip) => {
            copier.skips += 1;
            Ok(())
        }
        Some(ClashAnswer::Replace) if !ours_is_folder && !theirs_is_folder => {
            let swapped = copier.placer.replaced_by(copier.work, back)?;
            if matches!(swapped, Swapped::NotReplaced) {
                copier.skips += 1;
            }
            Ok(())
        }
        _ => {
            let kept = copier.placer.kept_both(from, name, into, target)?;
            if answer.is_none() {
                copier.work.problem(
                    &into.path_of(target),
                    ProblemCode::KeptBoth,
                    format!(
                        "Another file took this name meanwhile; kept both as {}",
                        kept.to_string_lossy()
                    ),
                );
            }
            Ok(())
        }
    }
}

fn merged(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    target: &Folder,
) -> Result<(), ItemError> {
    let source = from.child(name)?;
    for child in source.names()? {
        tree_move::move_item(copier, &source, &child, target)?;
    }
    match rustix::fs::unlinkat(from, name, AtFlags::REMOVEDIR) {
        Ok(()) | Err(Errno::NOTEMPTY) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn across(copier: &mut Copier<'_>, back: Way<'_>) -> Result<(), ItemError> {
    let Way {
        from, name, into, ..
    } = back;
    let work = copier.work;
    let source = from.path_of(name);
    let staging_name = copier.placer.temp_name(back.target);
    work.journal_temp_folder(&into.path);
    rustix::fs::mkdirat(into, &staging_name, Mode::from_raw_mode(STAGING_FOLDER))?;
    copier.placer.track(into, &staging_name);
    let staging = into.child(&staging_name)?;
    let problems = work.problem_count();
    let matched = work.with_mount_table(|table| Source::on(table, from.path()));
    copier.copied = Some(Copied::new(matched, &source, 0));
    let copying = copier.copy_entry(from, name, Landing::new(&staging, Building::Fresh, None));
    let copied = copier
        .copied
        .take()
        .expect("the record set above lasts through the copy");
    copying?;
    if work.problem_count() != problems {
        work.left_in_both(&source);
        return removing::remove_tree(into, &staging_name, None);
    }
    let skips = copier.skips;
    placed(
        copier,
        Way {
            from: &staging,
            ..back
        },
    )?;
    removing::remove_tree(into, &staging_name, None)?;
    if copier.skips != skips {
        return Ok(());
    }
    if let Err(error) = rustix::fs::syncfs(into) {
        work.left_in_both(&source);
        return Err(error.into());
    }
    let leftover = copied
        .remove_from(from, name, work)
        .inspect_err(|_| work.left_in_both(&source))?;
    if leftover == Leftover::Stayed {
        work.left_in_both(&source);
    }
    Ok(())
}
