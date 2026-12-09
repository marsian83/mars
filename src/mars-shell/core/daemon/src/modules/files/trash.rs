use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::io::Write as _;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use jiff::Zoned;

use super::super::fileops::mounts::{self, MountKind};
use super::moving::{self, MoveError};
use crate::util::fingerprint::Fingerprint;
use crate::util::wire_path;
#[cfg(not(test))]
use crate::util::xdg;
use mars_fetch::http::{self, Quoting};

pub(crate) const MOUNT_TABLE: &str = "/proc/self/mountinfo";
pub(crate) const GVFS_FILE_SYSTEM: &str = "fuse.gvfsd-fuse";
const STICKY: u32 = 0o1000;
const PRIVATE: u32 = 0o700;
pub(crate) const LONGEST_NAME_BYTES: usize = 255;
const MOST_LINKS: usize = 40;
pub(crate) const INFO_SUFFIX: &str = ".trashinfo";
const SHARED_TRASH: &str = ".Trash";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mount {
    pub top: PathBuf,
    pub file_system: String,
    pub super_options: String,
    pub read_only: bool,
}

#[must_use]
pub(crate) fn mounts(table: impl AsRef<[u8]>) -> Vec<Mount> {
    table
        .as_ref()
        .split(|byte| *byte == b'\n')
        .filter_map(mount_line)
        .collect()
}

fn mount_line(line: &[u8]) -> Option<Mount> {
    let split = line.windows(3).position(|window| window == b" - ")?;
    let (before, after) = (&line[..split], &line[split + 3..]);
    let fields: Vec<&[u8]> = before.split(|byte| *byte == b' ').collect();
    let read_only = fields
        .get(5)?
        .split(|byte| *byte == b',')
        .any(|option| option == b"ro");
    let mut described = after.split(|byte| *byte == b' ');
    let file_system = String::from_utf8_lossy(described.next()?).into_owned();
    let super_options = String::from_utf8_lossy(described.nth(1).unwrap_or_default()).into_owned();
    Some(Mount {
        top: PathBuf::from(OsString::from_vec(unescape_octal(fields.get(4)?))),
        file_system,
        super_options,
        read_only,
    })
}

fn unescape_octal(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    let mut at = 0;
    while at < field.len() {
        let code = (field[at] == b'\\')
            .then(|| field.get(at + 1..at + 4))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        if let Some(code) = code {
            out.push(code);
            at += 4;
        } else {
            out.push(field[at]);
            at += 1;
        }
    }
    out
}

fn mount_of<'table>(mounts: &'table [Mount], path: &Path) -> Option<&'table Mount> {
    mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.top))
        .max_by_key(|mount| mount.top.as_os_str().len())
}

#[must_use]
fn real_entry(path: &Path, untouched: &[Mount]) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => real_folder(parent, untouched).join(name),
        _ => path.to_path_buf(),
    }
}

#[must_use]
fn real_folder(path: &Path, untouched: &[Mount]) -> PathBuf {
    let mut real = PathBuf::from(if path.is_absolute() { "/" } else { "" });
    let mut ahead = parts_of(path);
    let mut links = 0;
    while let Some(part) = ahead.pop() {
        if part == ".." {
            real.pop();
            continue;
        }
        let next = real.join(&part);
        let target = (links < MOST_LINKS && touchable(&next, untouched))
            .then(|| fs::read_link(&next).ok())
            .flatten();
        let Some(target) = target else {
            real = next;
            continue;
        };
        links += 1;
        if target.is_absolute() {
            real = PathBuf::from("/");
        }
        ahead.extend(parts_of(&target));
    }
    real
}

fn parts_of(path: &Path) -> Vec<OsString> {
    path.components()
        .rev()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_os_string()),
            Component::ParentDir => Some(OsString::from("..")),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => None,
        })
        .collect()
}

fn touchable(path: &Path, untouched: &[Mount]) -> bool {
    !mount_of(untouched, path).is_some_and(|mount| {
        MountKind::from_file_system(&mount.file_system).known_by_its_path_only()
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TrashPlace {
    Home,
    Drive { top: PathBuf },
    NoTrashHere { why: &'static str },
    Refused { why: &'static str },
}

impl TrashPlace {
    #[must_use]
    pub(super) fn as_str(&self) -> &'static str {
        match self {
            TrashPlace::Home => "home",
            TrashPlace::Drive { .. } => "drive",
            TrashPlace::NoTrashHere { .. } | TrashPlace::Refused { .. } => "none",
        }
    }
}

pub(crate) fn home_trash() -> PathBuf {
    data_home().join("Trash")
}

#[cfg(not(test))]
fn data_home() -> PathBuf {
    xdg::data()
}

#[cfg(test)]
const TEST_DATA: &str = "mars-test-data-";

#[cfg(test)]
fn data_home() -> PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        forget_test_data_of_ended_runs();
        std::env::temp_dir().join(format!("{TEST_DATA}{}", std::process::id()))
    })
    .clone()
}

#[cfg(test)]
fn forget_test_data_of_ended_runs() {
    let Ok(found) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in found.flatten() {
        let name = entry.file_name();
        let ended = name
            .to_str()
            .and_then(|name| name.strip_prefix(TEST_DATA))
            .and_then(|pid| pid.parse::<u32>().ok())
            .is_some_and(|pid| !Path::new(&format!("/proc/{pid}")).exists());
        if ended && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            fs::remove_dir_all(entry.path()).ok();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DriveTrash {
    Usable,
    ReadOnly,
    LeftoverOnly { why: &'static str },
    Never { why: &'static str },
}

impl DriveTrash {
    #[must_use]
    fn of(mount: &Mount) -> DriveTrash {
        if mounts::mirrors_other_files(&mount.file_system) {
            return DriveTrash::Never {
                why: "its file system has no Trash",
            };
        }
        match MountKind::from_file_system(&mount.file_system) {
            MountKind::Virtual => DriveTrash::Never {
                why: "its file system has no Trash",
            },
            MountKind::Gvfs => DriveTrash::Never {
                why: "network places and phones have no Trash here",
            },
            MountKind::Fuse | MountKind::Network => DriveTrash::LeftoverOnly {
                why: "network places have no Trash here",
            },
            MountKind::Local | MountKind::Removable if mount.read_only => DriveTrash::ReadOnly,
            MountKind::Local | MountKind::Removable => DriveTrash::Usable,
        }
    }
}

pub(crate) struct MountTable {
    mounts: Vec<Mount>,
    home_trash_named: PathBuf,
    home: OnceLock<HomeTrash>,
}

struct HomeTrash {
    real: PathBuf,
    top: Option<PathBuf>,
}

impl MountTable {
    #[must_use]
    pub(crate) fn read() -> MountTable {
        MountTable::try_read().unwrap_or_else(|_| MountTable::new(Vec::new(), &home_trash()))
    }

    pub(crate) fn try_read() -> io::Result<MountTable> {
        let table = fs::read(MOUNT_TABLE)
            .inspect_err(|error| log::warn!("The mount table can't be read: {error}"))?;
        Ok(MountTable::new(mounts(&table), &home_trash()))
    }

    #[must_use]
    pub(crate) fn new(mounts: Vec<Mount>, home_trash: &Path) -> MountTable {
        MountTable {
            mounts,
            home_trash_named: home_trash.to_path_buf(),
            home: OnceLock::new(),
        }
    }

    fn home(&self) -> &HomeTrash {
        self.home.get_or_init(|| {
            let real = real_entry(&self.home_trash_named, &self.mounts);
            let top = mount_of(&self.mounts, &real).map(|mount| mount.top.clone());
            HomeTrash { real, top }
        })
    }

    #[must_use]
    pub(crate) fn mount_of(&self, real: &Path) -> Option<&Mount> {
        mount_of(&self.mounts, real)
    }

    #[must_use]
    pub(crate) fn real_entry(&self, path: &Path) -> PathBuf {
        real_entry(path, &self.mounts)
    }

    #[must_use]
    pub(crate) fn real_folder(&self, path: &Path) -> PathBuf {
        real_folder(path, &self.mounts)
    }

    #[must_use]
    pub(crate) fn takes_no_trash_inside(&self, folder: &Path) -> bool {
        match self.place_of(&self.real_folder(folder)) {
            TrashPlace::NoTrashHere { .. } => true,
            TrashPlace::Drive { top } => DriveTrashes::of(&top).cannot_be_made(&top),
            TrashPlace::Home | TrashPlace::Refused { .. } => false,
        }
    }

    #[must_use]
    pub(crate) fn mount_holding(&self, path: &Path) -> Option<&Mount> {
        self.mount_of(&self.real_entry(path))
    }

    #[must_use]
    pub(crate) fn mount_inside(&self, folder: &Path) -> Option<&Mount> {
        self.mount_of(&self.real_folder(folder))
    }

    pub(crate) fn drives(&self) -> impl Iterator<Item = (&Path, DriveTrash)> {
        self.mounts
            .iter()
            .enumerate()
            .filter(|(at, mount)| {
                !self.mounts[at + 1..]
                    .iter()
                    .any(|later| later.top == mount.top)
            })
            .filter(|(_, mount)| !self.holds_home_trash(mount))
            .map(|(_, mount)| (mount.top.as_path(), DriveTrash::of(mount)))
    }

    fn holds_home_trash(&self, mount: &Mount) -> bool {
        Some(&mount.top) == self.home().top.as_ref()
    }

    #[must_use]
    pub(crate) fn place_for(&self, path: &Path) -> TrashPlace {
        self.place_of(&self.real_entry(path))
    }

    fn place_of(&self, real: &Path) -> TrashPlace {
        let mount = self.mount_of(real);
        if self.in_a_trash(real, mount) {
            return TrashPlace::Refused {
                why: "it is already in the Trash",
            };
        }
        let Some(mount) = mount else {
            return TrashPlace::Refused {
                why: "it is on no mounted drive",
            };
        };
        if self.holds_home_trash(mount) {
            return TrashPlace::Home;
        }
        match DriveTrash::of(mount) {
            DriveTrash::Usable => TrashPlace::Drive {
                top: mount.top.clone(),
            },
            DriveTrash::ReadOnly => TrashPlace::Refused {
                why: "its drive is read-only",
            },
            DriveTrash::LeftoverOnly { why } | DriveTrash::Never { why } => {
                TrashPlace::NoTrashHere { why }
            }
        }
    }

    fn in_a_trash(&self, real: &Path, mount: Option<&Mount>) -> bool {
        if real.starts_with(&self.home().real) {
            return true;
        }
        let Some(mount) = mount.filter(|mount| !self.holds_home_trash(mount)) else {
            return false;
        };
        let Some(Component::Normal(first)) = real
            .strip_prefix(&mount.top)
            .ok()
            .and_then(|inside| inside.components().next())
        else {
            return false;
        };
        let first = first.to_string_lossy();
        let folds_case = mounts::folds_case(&mount.file_system);
        [own_drive_trash_name(), SHARED_TRASH.to_string()]
            .iter()
            .any(|trash| {
                if folds_case {
                    first.eq_ignore_ascii_case(trash)
                } else {
                    first == trash.as_str()
                }
            })
    }

    #[must_use]
    fn holds_its_trash(&self, real: &Path, place: &TrashPlace) -> bool {
        match place {
            TrashPlace::Home => self.home().real.starts_with(real),
            TrashPlace::Drive { top } => top.starts_with(real),
            TrashPlace::NoTrashHere { .. } | TrashPlace::Refused { .. } => false,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Trashed {
    #[serde(with = "wire_path::one")]
    pub trash: PathBuf,
    #[serde(with = "wire_path::one")]
    pub name: OsString,
    #[serde(with = "wire_path::one")]
    pub original: PathBuf,
    print: Fingerprint,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Parents {
    Make,
    MustExist,
}

fn private_dir(path: &Path, parents: Parents) -> io::Result<()> {
    let made = fs::DirBuilder::new()
        .recursive(parents == Parents::Make)
        .mode(PRIVATE)
        .create(path);
    if let Err(error) = made
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    own_dir(path)
}

fn own_dir(path: &Path) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    let ours = metadata.uid() == rustix::process::getuid().as_raw();
    if metadata.file_type().is_dir() && ours {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{} is not a folder of this user's own",
            path.display()
        )))
    }
}

struct DriveTrashes {
    in_shared: Option<PathBuf>,
    own: PathBuf,
}

impl DriveTrashes {
    fn of(top: &Path) -> DriveTrashes {
        let uid = rustix::process::getuid().as_raw();
        let shared = top.join(SHARED_TRASH);
        let usable_shared = shared
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_dir() && metadata.mode() & STICKY != 0);
        DriveTrashes {
            in_shared: usable_shared.then(|| shared.join(uid.to_string())),
            own: own_drive_trash(top),
        }
    }

    fn none_there(&self) -> bool {
        let gone = |path: &PathBuf| {
            path.symlink_metadata()
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        };
        self.in_shared.iter().all(gone) && gone(&self.own)
    }

    fn cannot_be_made(&self, top: &Path) -> bool {
        let unwritable =
            |folder: &Path| rustix::fs::access(folder, rustix::fs::Access::WRITE_OK).is_err();
        self.none_there()
            && unwritable(top)
            && self
                .in_shared
                .as_deref()
                .and_then(Path::parent)
                .is_none_or(unwritable)
    }

    fn chosen(self, usable: impl Fn(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
        if let Some(in_shared) = self.in_shared
            && usable(&in_shared).is_ok()
        {
            return Ok(in_shared);
        }
        usable(&self.own)?;
        Ok(self.own)
    }
}

fn drive_trash(top: &Path) -> io::Result<PathBuf> {
    DriveTrashes::of(top).chosen(|path| private_dir(path, Parents::MustExist))
}

#[must_use]
pub(crate) fn own_drive_trash(top: &Path) -> PathBuf {
    top.join(own_drive_trash_name())
}

fn own_drive_trash_name() -> String {
    let uid = rustix::process::getuid().as_raw();
    format!(".Trash-{uid}")
}

pub(super) fn trash_folder(place: &TrashPlace) -> io::Result<PathBuf> {
    let trash = match place {
        TrashPlace::Home => {
            let trash = home_trash();
            private_dir(&trash, Parents::Make)?;
            trash
        }
        TrashPlace::Drive { top } => drive_trash(top)?,
        TrashPlace::NoTrashHere { why } | TrashPlace::Refused { why } => {
            return Err(io::Error::other(*why));
        }
    };
    private_dir(&trash.join("files"), Parents::MustExist)?;
    private_dir(&trash.join("info"), Parents::MustExist)?;
    Ok(trash)
}

#[must_use]
pub(crate) fn trash_folder_if_present(place: &TrashPlace) -> Option<PathBuf> {
    let trash = match place {
        TrashPlace::Home => {
            let trash = home_trash();
            own_dir(&trash).ok()?;
            trash
        }
        TrashPlace::Drive { top } => DriveTrashes::of(top).chosen(own_dir).ok()?,
        TrashPlace::NoTrashHere { .. } | TrashPlace::Refused { .. } => return None,
    };
    own_dir(&trash.join("files")).ok()?;
    own_dir(&trash.join("info")).ok()?;
    Some(trash)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Untrashable {
    #[error("{0}")]
    NoTrashHere(&'static str),
    #[error("{0}")]
    Refused(&'static str),
    #[error(transparent)]
    Failed(#[from] io::Error),
}

#[derive(Debug)]
pub(crate) struct Usable {
    place: TrashPlace,
    recorded: PathBuf,
}

pub(crate) fn usable_place(path: &Path, table: &MountTable) -> Result<Usable, Untrashable> {
    let real = table.real_entry(path);
    let place = table.place_of(&real);
    if table.holds_its_trash(&real, &place) {
        return Err(Untrashable::Refused("the Trash is inside it"));
    }
    usable_at(place, &real, path)
}

#[cfg(test)]
pub(crate) fn usable_in(place: TrashPlace, path: &Path) -> Result<Usable, Untrashable> {
    usable_at(place, path, path)
}

fn usable_at(place: TrashPlace, real: &Path, path: &Path) -> Result<Usable, Untrashable> {
    let recorded = match &place {
        TrashPlace::NoTrashHere { why } => return Err(Untrashable::NoTrashHere(why)),
        TrashPlace::Refused { why } => return Err(Untrashable::Refused(why)),
        TrashPlace::Drive { top } => real
            .strip_prefix(top)
            .map_or_else(|_| path.to_path_buf(), Path::to_path_buf),
        TrashPlace::Home => path.to_path_buf(),
    };
    trash_folder(&place).map_err(|error| unmade(&place, error))?;
    Ok(Usable { place, recorded })
}

fn unmade(place: &TrashPlace, error: io::Error) -> Untrashable {
    let not_allowed = error.kind() == io::ErrorKind::PermissionDenied;
    match place {
        TrashPlace::Drive { top } if not_allowed && DriveTrashes::of(top).none_there() => {
            Untrashable::NoTrashHere("its drive doesn't let you make a Trash on it")
        }
        _ => Untrashable::Failed(error),
    }
}

fn info_text(recorded: &Path) -> String {
    let deleted = Zoned::now().strftime("%Y-%m-%dT%H:%M:%S");
    format!(
        "[Trash Info]\nPath={}\nDeletionDate={deleted}\n",
        http::quote_bytes(recorded.as_os_str().as_bytes(), Quoting::Path)
    )
}

fn reserved_info(
    info: &Path,
    name: &OsStr,
    number: u32,
) -> io::Result<Option<(OsString, fs::File)>> {
    let candidate = trash_name(name, number);
    let opened = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(info.join(info_name(&candidate)));
    match opened {
        Ok(file) => Ok(Some((candidate, file))),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(error),
    }
}

fn trash_name(name: &OsStr, number: u32) -> OsString {
    let suffix = if number == 1 {
        String::new()
    } else {
        format!(".{number}")
    };
    let room = LONGEST_NAME_BYTES - INFO_SUFFIX.len() - suffix.len();
    let mut kept = OsStr::from_bytes(cut_to_fit(name.as_bytes(), room)).to_os_string();
    kept.push(suffix);
    kept
}

#[must_use]
pub(crate) fn cut_to_fit(name: &[u8], room: usize) -> &[u8] {
    let cut = std::str::from_utf8(name)
        .map_or(name.len().min(room), |text| text.floor_char_boundary(room));
    &name[..cut]
}

pub(crate) fn trashed(original: &Path, usable: &Usable) -> io::Result<Trashed> {
    trashed_as(original, original, usable)
}

pub(crate) fn trashed_as(current: &Path, original: &Path, usable: &Usable) -> io::Result<Trashed> {
    recorded(current, original, usable)?.moved_in()
}

pub(crate) const TRASHED_TOGETHER: usize = 64;

#[derive(Clone)]
struct Bound {
    current: PathBuf,
    original: PathBuf,
    recorded: PathBuf,
    trash: PathBuf,
    name: OsString,
}

pub(crate) struct Recorded {
    bound: Bound,
    trash_name: OsString,
    number: u32,
    file: fs::File,
    synced: Option<io::Result<()>>,
    moved: bool,
}

pub(crate) fn recorded(current: &Path, original: &Path, usable: &Usable) -> io::Result<Recorded> {
    let name = original
        .file_name()
        .ok_or_else(|| io::Error::other("it has no name"))?;
    let bound = Bound {
        current: current.to_path_buf(),
        original: original.to_path_buf(),
        recorded: usable.recorded.clone(),
        trash: trash_folder(&usable.place)?,
        name: name.to_os_string(),
    };
    Recorded::first_free(bound, 1)
}

pub(crate) fn made_durable<'batch>(batch: impl IntoIterator<Item = &'batch mut Recorded>) {
    let mut batch: Vec<&mut Recorded> = batch.into_iter().collect();
    for recorded in &batch {
        started_writing_back(&recorded.file);
    }
    for recorded in &mut batch {
        recorded
            .synced
            .get_or_insert_with(|| synced(&recorded.file));
    }
}

fn started_writing_back(file: &fs::File) {
    rustix::fs::fadvise(file, 0, None, rustix::fs::Advice::DontNeed).ok();
}

fn synced(file: &fs::File) -> io::Result<()> {
    file.sync_data()?;
    #[cfg(test)]
    steps::note(steps::Step::Synced);
    Ok(())
}

impl Recorded {
    fn first_free(bound: Bound, from: u32) -> io::Result<Recorded> {
        let info = bound.trash.join("info");
        let mut number = from;
        let (trash_name, file) = loop {
            if let Some(reserved) = reserved_info(&info, &bound.name, number)? {
                break reserved;
            }
            number += 1;
        };
        let mut recorded = Recorded {
            bound,
            trash_name,
            number,
            file,
            synced: None,
            moved: false,
        };
        let text = info_text(&recorded.bound.recorded);
        recorded.file.write_all(text.as_bytes())?;
        Ok(recorded)
    }

    pub(crate) fn moved_in(mut self) -> io::Result<Trashed> {
        loop {
            self.synced.take().unwrap_or_else(|| synced(&self.file))?;
            if !self.still_holds_its_info() {
                self = self.recorded_again()?;
                continue;
            }
            match self.moved() {
                Ok(print) => return Ok(self.kept(print)),
                Err(MoveError::Taken) => self = self.under_next_name()?,
                Err(MoveError::Failed(error)) => return Err(error),
                Err(error @ MoveError::NoReplaceUnsupported) => {
                    return Err(io::Error::other(error));
                }
            }
        }
    }

    fn moved(&self) -> Result<Fingerprint, MoveError> {
        let current = &self.bound.current;
        let print = Fingerprint::read(current).map_err(|error| MoveError::Failed(error.into()))?;
        let inside = self.bound.trash.join("files").join(&self.trash_name);
        moving::moved_without_replacing(current, &inside)?;
        #[cfg(test)]
        steps::note(steps::Step::Moved);
        Ok(print)
    }

    fn recorded_again(self) -> io::Result<Recorded> {
        let from = self.number;
        self.recorded_from(from)
    }

    fn under_next_name(self) -> io::Result<Recorded> {
        let from = self.number + 1;
        self.recorded_from(from)
    }

    fn recorded_from(self, number: u32) -> io::Result<Recorded> {
        let bound = self.bound.clone();
        drop(self);
        Recorded::first_free(bound, number)
    }

    fn kept(mut self, print: Fingerprint) -> Trashed {
        self.moved = true;
        Trashed {
            print,
            trash: std::mem::take(&mut self.bound.trash),
            name: std::mem::take(&mut self.trash_name),
            original: std::mem::take(&mut self.bound.original),
        }
    }

    fn info_file(&self) -> PathBuf {
        self.bound
            .trash
            .join("info")
            .join(info_name(&self.trash_name))
    }

    fn still_holds_its_info(&self) -> bool {
        match (self.file.metadata(), self.info_file().symlink_metadata()) {
            (Ok(held), Ok(there)) => held.dev() == there.dev() && held.ino() == there.ino(),
            _ => false,
        }
    }
}

impl Drop for Recorded {
    fn drop(&mut self) {
        if self.moved || !self.still_holds_its_info() {
            return;
        }
        let info_file = self.info_file();
        if let Err(cleanup) = fs::remove_file(&info_file) {
            log::warn!("{} was left behind: {cleanup}", info_file.display());
        }
    }
}

#[cfg(test)]
pub(crate) mod steps;

#[must_use]
pub(crate) fn info_name(trash_name: &OsStr) -> OsString {
    let mut name = trash_name.to_os_string();
    name.push(INFO_SUFFIX);
    name
}

#[must_use]
pub(crate) fn trash_name_of_info(info_name: &OsStr) -> Option<&OsStr> {
    info_name
        .as_bytes()
        .strip_suffix(INFO_SUFFIX.as_bytes())
        .map(OsStr::from_bytes)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum RestoreError {
    #[error("it is no longer in the Trash")]
    Gone,
    #[error("{0}")]
    Move(#[from] MoveError),
}

pub(crate) fn restored(trashed: &Trashed) -> Result<(), RestoreError> {
    let inside = trashed.trash.join("files").join(&trashed.name);
    if !Fingerprint::read(&inside).is_ok_and(|now| now.same_item(&trashed.print)) {
        return Err(RestoreError::Gone);
    }
    moving::moved_without_replacing(&inside, &trashed.original)?;
    let info = trashed
        .trash
        .join("info")
        .join(info_name(OsStr::new(&trashed.name)));
    fs::remove_file(info).map_err(|error| RestoreError::Move(MoveError::Failed(error)))
}

#[cfg(test)]
mod tests;
