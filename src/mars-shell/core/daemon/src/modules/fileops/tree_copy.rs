use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

use super::super::props::permissions::Before;
use super::clash_list::Answers;
use super::copied::Copied;
use super::durable::Durable;
use super::fat::{self, Fat};
use super::file_data::{self, DataPath};
use super::job::{ClashAnswer, Halt, ItemError, LandedAs, ProblemCode, SettledClash};
use super::manifest::{Contents, Room};
use super::metadata;
use super::mounts::MountKind;
use super::placing::{Placed, Placer, Way};
use super::progress::Totals;
use super::removing;
use super::tree_move::LateWalk;
use super::undo::{MergedFolder, Undoable};
use super::walking::{self, Folder};
use super::work::Work;
use crate::util::fingerprint::{Fingerprint, ItemId};

const SOURCE_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);
const NEW_FILE_FLAGS: OFlags = OFlags::WRONLY
    .union(OFlags::CREATE)
    .union(OFlags::EXCL)
    .union(OFlags::CLOEXEC);
const PRIVATE_FOLDER: u32 = 0o700;
const PRIVATE_FILE: u32 = 0o600;
const PERMISSION_BITS: u32 = 0o777;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Building {
    Fresh,
    Shared,
    Beside,
}

#[derive(Clone, Copy)]
pub(super) struct Landing<'folder> {
    pub into: &'folder Folder,
    pub building: Building,
    pub answer: Option<ClashAnswer>,
    pub as_name: Option<&'folder OsStr>,
    copied_from: Option<ItemId>,
}

impl<'folder> Landing<'folder> {
    #[must_use]
    pub(super) fn new(
        into: &'folder Folder,
        building: Building,
        answer: Option<ClashAnswer>,
    ) -> Landing<'folder> {
        Landing {
            into,
            building,
            answer,
            as_name: None,
            copied_from: None,
        }
    }

    #[must_use]
    fn renamed(self, as_name: &'folder OsStr) -> Landing<'folder> {
        Landing {
            answer: Some(ClashAnswer::KeepBoth),
            as_name: Some(as_name),
            ..self
        }
    }

    #[must_use]
    fn named<'name>(&self, name: &'name OsStr) -> &'name OsStr
    where
        'folder: 'name,
    {
        self.as_name.unwrap_or(name)
    }

    #[must_use]
    fn within<'inner>(&self, into: &'inner Folder, building: Building) -> Landing<'inner> {
        Landing::new(into, building, self.answer)
    }
}

pub(super) struct Landed {
    pub folder: PathBuf,
    pub name: OsString,
    pub now_at: PathBuf,
    pub print: Fingerprint,
    pub contents: Contents,
    pub copied_from: Option<ItemId>,
}

pub(super) struct Listing {
    contents: Contents,
    copied_from: Option<ItemId>,
    room_before: Option<Room>,
}

struct Renamed {
    source: PathBuf,
    made: PathBuf,
}

pub(super) struct Copier<'work> {
    pub work: &'work Work,
    pub placer: Placer,
    pub target: MountKind,
    pub skips: usize,
    pub landed: Vec<Landed>,
    pub answers: Cow<'work, Answers>,
    pub fat: Option<Fat>,
    pub durable: Option<Durable>,
    pub listing_room: Option<Room>,
    pub copied: Option<Copied>,
    pub late_walk: LateWalk,
    pub scanned_entries: usize,
    pub walked_late: Totals,
    settled_before: HashMap<&'work Path, &'work LandedAs>,
    renamed_inside: Vec<Renamed>,
    unfinished_left: usize,
    data: DataPath,
}

impl<'work> Copier<'work> {
    #[must_use]
    pub(super) fn new(work: &'work Work, target: MountKind) -> Copier<'work> {
        Copier {
            work,
            placer: Placer::new(work.id, target),
            target,
            skips: 0,
            landed: Vec::new(),
            answers: Cow::Owned(Answers::default()),
            fat: None,
            durable: None,
            listing_room: None,
            copied: None,
            late_walk: LateWalk::Off,
            scanned_entries: 0,
            walked_late: Totals::default(),
            settled_before: (work.request.settled_clashes.iter())
                .map(|clash| (clash.source.as_path(), &clash.landed))
                .collect(),
            renamed_inside: Vec::new(),
            unfinished_left: 0,
            data: DataPath {
                keeps_holes: target.keeps_holes(),
                syncs_as_it_goes: target.needs_flush(),
            },
        }
    }

    pub(super) fn list_contents_where_no_trash(&mut self, into: &Path) {
        if self
            .work
            .with_mount_table(|table| table.takes_no_trash_inside(into))
        {
            self.listing_room = Some(Room::FULL);
        }
    }

    pub(super) fn copy_item(
        &mut self,
        from: &Folder,
        name: &OsStr,
        landing: Landing<'_>,
    ) -> Result<(), Halt> {
        let copied = self.copy_entry(from, name, landing);
        self.work.noted(&from.path_of(name), copied)
    }

    pub(super) fn finish_into(
        &mut self,
        from: &Folder,
        name: &OsStr,
        landed: &LandedAs,
    ) -> Result<(), Halt> {
        let Some(target) = landed_folder(self.work, landed) else {
            return Ok(());
        };
        let finished = from
            .child(name)
            .map_err(ItemError::from)
            .and_then(|source| self.fill_in(&source, &target));
        self.work.noted(&from.path_of(name), finished)
    }

    pub(super) fn copy_entry(
        &mut self,
        from: &Folder,
        name: &OsStr,
        landing: Landing<'_>,
    ) -> Result<(), ItemError> {
        let stat = from.stat_of(name)?;
        let copying = self.copied_whole(from, name, &stat, landing);
        if let Some(copied) = &mut self.copied {
            copied.note(from, name, &stat, matches!(copying, Ok(true)));
        }
        copying.map(drop)
    }

    fn copied_whole(
        &mut self,
        from: &Folder,
        name: &OsStr,
        stat: &Stat,
        landing: Landing<'_>,
    ) -> Result<bool, ItemError> {
        let proposed = self.fat.and_then(|_| fat::proposed_name(name));
        let landing = match &proposed {
            None => landing,
            Some(_) if self.answers.skips_bad_name(&from.path_of(name)) => {
                self.skips += 1;
                return Ok(false);
            }
            Some(proposed) => landing.renamed(proposed),
        };
        if let Some(earlier) = self.landed_earlier(&from.path_of(name)) {
            return self.finished_earlier(from, name, earlier);
        }
        let landed_before = self.landed.len();
        let copied = self.copied_by_kind(from, name, stat, landing)?;
        if landing.building == Building::Fresh && landing.as_name.is_some() {
            self.renamed_inside.push(Renamed {
                source: from.path_of(name),
                made: landing.into.path_of(landing.named(name)),
            });
        }
        if let Some(landed) = self.landed.get(landed_before..).and_then(<[Landed]>::last)
            && self.settled_a_clash(landing, name, landed)
        {
            self.note_clash_settled(from.path_of(name), &landed.now_at);
        }
        Ok(copied)
    }

    pub(super) fn finished_earlier(
        &mut self,
        from: &Folder,
        name: &OsStr,
        earlier: &LandedAs,
    ) -> Result<bool, ItemError> {
        if !earlier.print.is_folder() {
            self.skips += 1;
            return Ok(false);
        }
        self.work.progress.add_item();
        let source = from.child(name)?;
        self.note_merged(&source)?;
        self.fill_in(&source, &Folder::open(&earlier.path)?)?;
        self.note_clash_settled(from.path_of(name), &earlier.path);
        Ok(true)
    }

    fn note_merged(&mut self, source: &Folder) -> Result<(), Errno> {
        if let Some(copied) = &mut self.copied {
            copied.note_merged(MergedFolder {
                path: source.path.clone(),
                before: Before::of(&source.stat()?),
            });
        }
        Ok(())
    }

    fn copied_by_kind(
        &mut self,
        from: &Folder,
        name: &OsStr,
        stat: &Stat,
        landing: Landing<'_>,
    ) -> Result<bool, ItemError> {
        match walking::file_type(stat) {
            FileType::Directory => self.copy_folder(from, name, landing),
            FileType::RegularFile => self.copy_file(from, name, landing),
            FileType::Symlink => self.copy_link(from, name, stat, landing),
            FileType::Fifo => {
                let Landing { into, building, .. } = landing;
                let made = self.made_name(into, landing.named(name), building);
                let mode = Mode::from_raw_mode(stat.st_mode & PERMISSION_BITS);
                rustix::fs::mknodat(into, &made, FileType::Fifo, mode, 0)?;
                self.landed(landing, &made, name, true)
            }
            _ => Err(ItemError::Problem {
                code: ProblemCode::Special,
                error: Errno::OPNOTSUPP,
            }),
        }
    }

    #[must_use]
    pub(super) fn landed_earlier(&self, source: &Path) -> Option<&'work LandedAs> {
        self.settled_before.get(source).copied().filter(|landed| {
            Fingerprint::read(&landed.path)
                .is_ok_and(|now| now.same_item(&landed.print) || now.looks_like(&landed.print))
        })
    }

    pub(super) fn note_clash_settled(&self, source: PathBuf, now_at: &Path) {
        if let Ok(print) = Fingerprint::read(now_at) {
            self.work.settled_clash(SettledClash {
                source,
                landed: LandedAs {
                    path: now_at.to_path_buf(),
                    print,
                },
            });
        }
    }

    fn note_renamed_inside(&mut self, made: &Path, now_at: &Path) {
        for renamed in std::mem::take(&mut self.renamed_inside) {
            if let Ok(inside) = renamed.made.strip_prefix(made) {
                self.note_clash_settled(renamed.source, &now_at.join(inside));
            }
        }
    }

    fn settled_a_clash(&self, landing: Landing<'_>, name: &OsStr, landed: &Landed) -> bool {
        let wanted = landing.into.path_of(landing.named(name));
        landing.building == Building::Shared
            && landed.folder.join(&landed.name) == wanted
            && (landing.as_name.is_some()
                || landed.now_at != wanted
                || self.answers.for_existing(&wanted).is_some())
    }

    fn fill_in(&mut self, source: &Folder, target: &Folder) -> Result<(), ItemError> {
        let skipping = Landing::new(target, Building::Shared, Some(ClashAnswer::Skip));
        self.copy_children(source, skipping)
    }

    pub(super) fn link_item(&mut self, source: &Path, into: &Folder) -> Result<(), Halt> {
        let Some(name) = source.file_name() else {
            return Ok(());
        };
        let linked = self.made_link(source, into, name);
        self.work.noted(source, linked)
    }

    fn made_link(&mut self, source: &Path, into: &Folder, name: &OsStr) -> Result<(), ItemError> {
        let made = self.made_name(into, name, Building::Shared);
        rustix::fs::symlinkat(source, into, &made)?;
        self.landed(
            Landing::new(into, Building::Shared, None),
            &made,
            name,
            true,
        )
        .map(drop)
    }

    fn made_name(&mut self, into: &Folder, name: &OsStr, building: Building) -> OsString {
        if building == Building::Fresh {
            return name.to_os_string();
        }
        let temp = self.placer.temp_name(name);
        self.work.journal_temp_folder(&into.path);
        self.placer.track(into, &temp);
        temp
    }

    fn copy_folder(
        &mut self,
        from: &Folder,
        name: &OsStr,
        landing: Landing<'_>,
    ) -> Result<bool, ItemError> {
        let Landing { into, building, .. } = landing;
        let source = from.child(name)?;
        let merges = building == Building::Shared
            && landing.as_name.is_none()
            && into
                .stat_of(name)
                .is_ok_and(|existing| walking::is_folder(&existing));
        if merges {
            let target = into.child(name)?;
            self.note_merged(&source)?;
            self.work.progress.add_item();
            self.copy_children(&source, landing.within(&target, Building::Shared))?;
            return Ok(true);
        }
        let landing = Landing {
            copied_from: identity_to_land(&source, building),
            ..landing
        };
        let made = self.made_name(into, landing.named(name), building);
        rustix::fs::mkdirat(into, &made, Mode::from_raw_mode(PRIVATE_FOLDER))?;
        let filled = self.filled_folder(&source, &made, name, landing);
        if building == Building::Fresh && matches!(filled, Err(ItemError::Problem { .. })) {
            self.remove_unfinished(into, &made);
        }
        filled
    }

    fn filled_folder(
        &mut self,
        source: &Folder,
        made: &OsStr,
        name: &OsStr,
        landing: Landing<'_>,
    ) -> Result<bool, ItemError> {
        let target = landing.into.child(made)?;
        self.work.progress.add_item();
        let unfinished_left = self.unfinished_left;
        self.copy_children(source, landing.within(&target, Building::Fresh))?;
        if self.unfinished_left != unfinished_left {
            self.hold_back(&source.path, landing.into, made, landing.building);
            return Ok(false);
        }
        let stat = source.stat()?;
        let whole = self.metadata_kept(
            &source.path,
            metadata::copy_metadata(source.as_fd(), &stat, target.as_fd()),
        );
        if let Some(durable) = &mut self.durable {
            durable.folder_changed(&target)?;
        }
        self.landed(landing, made, name, whole)
    }

    fn hold_back(&self, folder: &Path, into: &Folder, made: &OsStr, building: Building) {
        if building == Building::Fresh {
            return;
        }
        let why = match removed_entirely(into, made) {
            Ok(()) => "It wasn't put in place: a file inside it couldn't be finished, so its copy \
                       was removed"
                .to_string(),
            Err(error) => format!(
                "It wasn't put in place: an unfinished copy inside it couldn't be removed: {error}"
            ),
        };
        self.work.problem(folder, ProblemCode::Failed, why);
    }

    fn copy_children(&mut self, source: &Folder, landing: Landing<'_>) -> Result<(), ItemError> {
        for child in source.names()? {
            self.copy_item(source, &child, landing)?;
        }
        Ok(())
    }

    fn copy_file(
        &mut self,
        from: &Folder,
        name: &OsStr,
        landing: Landing<'_>,
    ) -> Result<bool, ItemError> {
        let Landing { into, building, .. } = landing;
        let source = rustix::fs::openat(from, name, SOURCE_FLAGS, Mode::empty())?;
        let stat = rustix::fs::fstat(&source)?;
        if walking::file_type(&stat) != FileType::RegularFile {
            return Err(ItemError::Problem {
                code: ProblemCode::Special,
                error: Errno::OPNOTSUPP,
            });
        }
        if let Some(largest) = self.fat.and_then(Fat::largest_file)
            && walking::size_of(&stat) > largest
        {
            self.work.problem(
                &from.path_of(name),
                ProblemCode::TooBig,
                "This drive is FAT32, which holds files up to 4 GB; nothing of it was written"
                    .into(),
            );
            return Ok(false);
        }
        self.work
            .progress
            .set_current(Some(name.to_string_lossy().into_owned()));
        let made = self.made_name(into, landing.named(name), building);
        let target = rustix::fs::openat(
            into,
            &made,
            NEW_FILE_FLAGS,
            Mode::from_raw_mode(PRIVATE_FILE),
        )?;
        let written = self.written(source.as_fd(), &stat, target.as_fd(), &from.path_of(name));
        drop(target);
        let whole = match written {
            Ok(whole) => whole,
            Err(error) => {
                self.remove_unfinished(into, &made);
                return Err(error);
            }
        };
        self.work.progress.add_item();
        self.landed(landing, &made, name, whole)
    }

    fn written(
        &mut self,
        source: BorrowedFd<'_>,
        stat: &Stat,
        target: BorrowedFd<'_>,
        path: &Path,
    ) -> Result<bool, ItemError> {
        file_data::copy_data(source, stat, target, self.data, self.work)?;
        let whole = self.metadata_kept(path, metadata::copy_metadata(source, stat, target));
        if let Some(durable) = &mut self.durable {
            durable.file_written(target)?;
        }
        Ok(whole)
    }

    fn remove_unfinished(&mut self, into: &Folder, made: &OsStr) {
        if let Err(error) = removed_entirely(into, made) {
            self.unfinished_left += 1;
            self.work.problem(
                &into.path_of(made),
                ProblemCode::Failed,
                format!("Its unfinished copy couldn't be removed: {error}"),
            );
        }
    }

    fn copy_link(
        &mut self,
        from: &Folder,
        name: &OsStr,
        stat: &Stat,
        landing: Landing<'_>,
    ) -> Result<bool, ItemError> {
        let Landing { into, building, .. } = landing;
        let points_to = rustix::fs::readlinkat(from, name, Vec::new())?;
        let made = self.made_name(into, landing.named(name), building);
        rustix::fs::symlinkat(points_to.as_c_str(), into, &made)?;
        let whole = self.metadata_kept(
            &from.path_of(name),
            metadata::copy_link_times(into, &made, stat),
        );
        self.work.progress.add_item();
        self.landed(landing, &made, name, whole)
    }

    fn landed(
        &mut self,
        landing: Landing<'_>,
        made: &OsStr,
        name: &OsStr,
        whole: bool,
    ) -> Result<bool, ItemError> {
        let placed = self.placed(landing, made, name)?;
        Ok(placed && whole)
    }

    fn placed(
        &mut self,
        landing: Landing<'_>,
        made: &OsStr,
        name: &OsStr,
    ) -> Result<bool, ItemError> {
        let name = landing.named(name);
        let Landing {
            into,
            building,
            answer,
            ..
        } = landing;
        let path = into.path_of(name);
        let answer = match building {
            Building::Fresh => return Ok(true),
            Building::Shared if landing.as_name.is_none() => {
                self.answers.for_existing(&path).or(answer)
            }
            Building::Shared => answer,
            Building::Beside => Some(ClashAnswer::KeepBoth),
        };
        let listing = Listing {
            copied_from: landing.copied_from,
            ..self.listed_before_landing(into, made)
        };
        let final_name =
            match self
                .placer
                .place(self.work, Way::within(into, made, name), answer)?
            {
                Placed::Named(placed) => placed,
                Placed::Replaced { name, old } => {
                    self.work.undoable(Undoable::Trashed(old));
                    name
                }
                Placed::Skipped | Placed::NotReplaced => {
                    self.not_landed(&listing);
                    self.skips += 1;
                    return Ok(false);
                }
                Placed::KeptBothLate(kept) => {
                    self.work.problem(
                        &path,
                        ProblemCode::KeptBoth,
                        format!(
                            "Another file took this name meanwhile; kept both as {}",
                            kept.to_string_lossy()
                        ),
                    );
                    kept
                }
            };
        self.note_landed(into, name, &final_name, listing);
        self.note_renamed_inside(&into.path_of(made), &into.path_of(&final_name));
        if let Some(durable) = &mut self.durable {
            durable.folder_changed(into)?;
        }
        Ok(true)
    }

    pub(super) fn note_landed(
        &mut self,
        into: &Folder,
        name: &OsStr,
        final_name: &OsStr,
        listing: Listing,
    ) {
        let now_at = into.path_of(final_name);
        if let Ok(print) = Fingerprint::read(&now_at) {
            self.landed.push(Landed {
                folder: into.path.clone(),
                name: name.to_os_string(),
                now_at,
                print,
                contents: listing.contents,
                copied_from: listing.copied_from,
            });
        }
    }

    pub(super) fn listed_before_landing(&mut self, folder: &Folder, made: &OsStr) -> Listing {
        let room_before = self.listing_room;
        let contents = self.contents_of(folder, made);
        Listing {
            contents,
            copied_from: None,
            room_before,
        }
    }

    pub(super) fn not_landed(&mut self, listing: &Listing) {
        self.listing_room = listing.room_before;
    }

    fn contents_of(&mut self, folder: &Folder, made: &OsStr) -> Contents {
        let Some(room) = self.listing_room.as_mut() else {
            return Contents::Unlisted;
        };
        let Ok(print) = Fingerprint::read_at(folder, made) else {
            return Contents::Unlisted;
        };
        if !print.is_folder() {
            return Contents::Unlisted;
        }
        folder.child(made).map_or(Contents::Unlisted, |top| {
            Contents::listed(&top, print, room)
        })
    }

    fn metadata_kept(&self, path: &Path, outcome: Result<(), Errno>) -> bool {
        let Err(error) = outcome else {
            return true;
        };
        let expected = matches!(error, Errno::OPNOTSUPP | Errno::PERM);
        if expected && !self.target.reports_metadata_failures() {
            return true;
        }
        self.work.problem(
            path,
            ProblemCode::Metadata,
            format!("Its details weren't all kept: {error}"),
        );
        false
    }
}

fn identity_to_land(source: &Folder, building: Building) -> Option<ItemId> {
    if building == Building::Fresh {
        return None;
    }
    Fingerprint::of_open(source).ok().map(|print| print.item())
}

pub(super) fn landed_folder(work: &Work, landed: &LandedAs) -> Option<Folder> {
    if !landed.print.is_folder() {
        return None;
    }
    let same = Folder::holding(&landed.path)
        .and_then(|(parent, name)| parent.child(&name))
        .ok()
        .filter(|folder| {
            Fingerprint::of_open(folder).is_ok_and(|now| now.same_item(&landed.print))
        });
    if same.is_none() {
        work.problem(
            &landed.path,
            ProblemCode::Changed,
            "The folder its first try made has moved or changed, so nothing more was added".into(),
        );
    }
    same
}

fn removed_entirely(into: &Folder, made: &OsStr) -> Result<(), Errno> {
    removing::remove_tree(into, made, None).map_err(|error| match error {
        ItemError::Problem { error, .. } => error,
        ItemError::Halt(Halt::NoSpace) => Errno::NOSPC,
        ItemError::Halt(Halt::ReadOnly) => Errno::ROFS,
        ItemError::Halt(Halt::Canceled | Halt::Told) => Errno::CANCELED,
    })
}
