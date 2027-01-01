use std::ffi::{OsStr, OsString};
use std::path::Path;

use rustix::fs::{Mode, RenameFlags};
use rustix::io::Errno;

use super::job::{Halt, ItemError, LandedAs};
use super::placing;
use super::tree_copy::{Copier, Landed};
use super::undo::Undoable;
use super::walking::Folder;
use super::work::Work;

const STAGING_MODE: u32 = 0o700;

pub(super) fn staging_folder(
    copier: &mut Copier<'_>,
    into: &Folder,
    name: &OsStr,
) -> Result<OsString, ItemError> {
    let staging = copier.placer.temp_name(name);
    copier.work.journal_temp_folder(&into.path);
    rustix::fs::mkdirat(into, &staging, Mode::from_raw_mode(STAGING_MODE))?;
    copier.placer.track(into, &staging);
    Ok(staging)
}

pub(super) fn landed_numbered(
    copier: &mut Copier<'_>,
    from: &Folder,
    name: &OsStr,
    into: &Folder,
    wanted: &OsStr,
) -> Result<Option<LandedAs>, ItemError> {
    let listing = copier.listed_before_landing(from, name);
    let mut number = 1;
    loop {
        let target = if number == 1 {
            wanted.to_os_string()
        } else {
            placing::numbered(wanted, number)
        };
        match rustix::fs::renameat_with(from, name, into, &target, RenameFlags::NOREPLACE) {
            Ok(()) => {
                copier.note_landed(into, &target, &target, listing);
                return Ok(copier.landed.last().map(|landed| LandedAs {
                    path: landed.now_at.clone(),
                    print: landed.print,
                }));
            }
            Err(Errno::EXIST) => number += 1,
            Err(error) => return Err(error.into()),
        }
    }
}

pub(super) fn keep_undoable(copier: &mut Copier<'_>, came_from: &Path) {
    for Landed {
        now_at,
        print,
        contents,
        ..
    } in std::mem::take(&mut copier.landed)
    {
        copier.work.undoable(Undoable::Placed {
            now_at,
            came_from: came_from.to_path_buf(),
            print,
            contents,
            copied_from: None,
        });
    }
}

pub(super) fn settle_sources(
    work: &Work,
    failures: usize,
    landed: Option<&LandedAs>,
    outcome: Result<(), Halt>,
) -> Result<(), Halt> {
    for source in &work.request.sources {
        match (&outcome, landed) {
            (Ok(()), _) => work.settled(source, failures, landed.cloned()),
            (Err(_), Some(landed)) => work.landed_then_halted(source, landed.clone()),
            (Err(_), None) => {}
        }
    }
    outcome
}
