use std::fs::File;
use std::io;
use std::io::Read;
use std::io::Write;
use std::os::fd::AsFd;
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::AtFlags;
use rustix::fs::Dir;
use rustix::fs::FileType;
use rustix::fs::Gid;
use rustix::fs::Mode;
use rustix::fs::OFlags;
use rustix::fs::ResolveFlags;
use rustix::fs::Stat;
use rustix::fs::Uid;
use rustix::io::Errno;

const TEMPORARY_SUFFIX: &str = ".mars-new";
const PERMISSION_BITS: u32 = 0o7777;
const STAY_INSIDE: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_MAGICLINKS);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    pub uid: u32,
    pub gid: u32,
}

impl Owner {
    pub const ROOT: Self = Self { uid: 0, gid: 0 };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Exact { mode: u32, owner: Owner },
    FatVolume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetEntry {
    Directory {
        path: String,
        access: Access,
    },
    File {
        path: String,
        contents: Vec<u8>,
        access: Access,
    },
    Link {
        path: String,
        points_to: String,
    },
    Absent {
        path: String,
    },
}

impl TargetEntry {
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Directory { path, .. }
            | Self::File { path, .. }
            | Self::Link { path, .. }
            | Self::Absent { path } => path,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{path}: {source}")]
pub struct EntryError {
    pub path: String,
    pub source: io::Error,
}

pub(crate) fn place_all(root: &Path, entries: &[TargetEntry]) -> Result<(), EntryError> {
    let root_dir = open_root(root).map_err(|source| EntryError {
        path: "/".to_owned(),
        source,
    })?;
    for entry in entries {
        place(&root_dir, entry).map_err(|source| EntryError {
            path: entry.path().to_owned(),
            source,
        })?;
    }
    Ok(())
}

pub(crate) fn read(root: &Path, path: &str) -> Result<Vec<u8>, EntryError> {
    in_root(root, path, |root_dir| {
        let (parent, name) = split(path)?;
        let dir = open_dir(root_dir, &parent)?;
        read_file(&dir, &name)
    })
}

pub(crate) fn status(root: &Path, path: &str) -> Result<Option<Stat>, EntryError> {
    in_root(root, path, |root_dir| {
        let (parent, name) = split(path)?;
        let dir = match open_dir(root_dir, &parent) {
            Ok(dir) => dir,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        match rustix::fs::statat(&dir, name.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => Ok(Some(stat)),
            Err(Errno::NOENT) => Ok(None),
            Err(error) => Err(error.into()),
        }
    })
}

pub(crate) fn names_in(root: &Path, path: &str) -> Result<Vec<String>, EntryError> {
    in_root(root, path, |root_dir| {
        let dir = open_dir(root_dir, relative(path)?)?;
        let mut names = Vec::new();
        for entry in Dir::read_from(&dir)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if name != "." && name != ".." {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    })
}

#[must_use]
pub fn is_regular_file(stat: &Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
}

#[must_use]
pub fn is_directory(stat: &Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode) == FileType::Directory
}

fn in_root<T>(
    root: &Path,
    path: &str,
    action: impl FnOnce(&OwnedFd) -> io::Result<T>,
) -> Result<T, EntryError> {
    open_root(root)
        .and_then(|root_dir| action(&root_dir))
        .map_err(|source| EntryError {
            path: path.to_owned(),
            source,
        })
}

fn place(root: &OwnedFd, entry: &TargetEntry) -> io::Result<()> {
    match entry {
        TargetEntry::Directory { path, access } => place_directory(root, path, *access),
        TargetEntry::File {
            path,
            contents,
            access,
        } => place_file(root, path, contents, *access),
        TargetEntry::Link { path, points_to } => place_link(root, path, points_to),
        TargetEntry::Absent { path } => {
            let (parent, name) = split(path)?;
            let dir = match open_dir(root, &parent) {
                Ok(dir) => dir,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            };
            remove_if_present(&dir, &name)?;
            rustix::fs::fsync(&dir)?;
            Ok(())
        }
    }
}

fn place_directory(root: &OwnedFd, path: &str, access: Access) -> io::Result<()> {
    let mut current = open_dir(root, "")?;
    for component in relative(path)?.split('/') {
        let created = match rustix::fs::mkdirat(&current, component, Mode::RWXU) {
            Ok(()) => true,
            Err(Errno::EXIST) => false,
            Err(error) => return Err(error.into()),
        };
        let next = open_dir(&current, component)?;
        if created {
            set_access(&next, access)?;
            rustix::fs::fsync(&current)?;
        }
        current = next;
    }
    Ok(())
}

fn place_file(root: &OwnedFd, path: &str, contents: &[u8], access: Access) -> io::Result<()> {
    let (parent, name) = split(path)?;
    let dir = open_dir(root, &parent)?;
    let temporary = format!("{name}{TEMPORARY_SUFFIX}");
    remove_if_present(&dir, &temporary)?;
    let created = rustix::fs::openat(
        &dir,
        temporary.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?;
    let mut file = File::from(created);
    file.write_all(contents)?;
    set_access(&file, access)?;
    file.sync_all()?;
    rustix::fs::renameat(&dir, temporary.as_str(), &dir, name.as_str())?;
    rustix::fs::fsync(&dir)?;
    if read_file(&dir, &name)? != contents {
        return Err(reads_back_differently());
    }
    check_access(&dir, &name, access)
}

fn place_link(root: &OwnedFd, path: &str, points_to: &str) -> io::Result<()> {
    let (parent, name) = split(path)?;
    let dir = open_dir(root, &parent)?;
    let temporary = format!("{name}{TEMPORARY_SUFFIX}");
    remove_if_present(&dir, &temporary)?;
    rustix::fs::symlinkat(points_to, &dir, temporary.as_str())?;
    rustix::fs::renameat(&dir, temporary.as_str(), &dir, name.as_str())?;
    rustix::fs::fsync(&dir)?;
    let read_back = rustix::fs::readlinkat(&dir, name.as_str(), Vec::new())?;
    if read_back.as_bytes() != points_to.as_bytes() {
        return Err(reads_back_differently());
    }
    Ok(())
}

fn set_access<Fd: AsFd>(fd: Fd, access: Access) -> io::Result<()> {
    let Access::Exact { mode, owner } = access else {
        return Ok(());
    };
    rustix::fs::fchown(
        &fd,
        Some(Uid::from_raw(owner.uid)),
        Some(Gid::from_raw(owner.gid)),
    )?;
    rustix::fs::fchmod(&fd, Mode::from_raw_mode(mode))?;
    Ok(())
}

fn check_access(dir: &OwnedFd, name: &str, access: Access) -> io::Result<()> {
    let Access::Exact { mode, owner } = access else {
        return Ok(());
    };
    let stat = rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let exact = stat.st_mode & PERMISSION_BITS == mode
        && stat.st_uid == owner.uid
        && stat.st_gid == owner.gid;
    if exact {
        Ok(())
    } else {
        Err(reads_back_differently())
    }
}

fn read_file(dir: &OwnedFd, name: &str) -> io::Result<Vec<u8>> {
    let opened = rustix::fs::openat2(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
        STAY_INSIDE,
    )?;
    let mut contents = Vec::new();
    File::from(opened).read_to_end(&mut contents)?;
    Ok(contents)
}

fn remove_if_present(dir: &OwnedFd, name: &str) -> io::Result<()> {
    match rustix::fs::unlinkat(dir, name, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn open_root(root: &Path) -> io::Result<OwnedFd> {
    Ok(rustix::fs::open(
        root,
        OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
    )?)
}

fn open_dir(base: &OwnedFd, relative_path: &str) -> io::Result<OwnedFd> {
    let path = if relative_path.is_empty() {
        "."
    } else {
        relative_path
    };
    Ok(rustix::fs::openat2(
        base,
        path,
        OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
        STAY_INSIDE,
    )?)
}

fn relative(path: &str) -> io::Result<&str> {
    let Some(inside) = path.strip_prefix('/') else {
        return Err(not_a_target_path());
    };
    let plain = !inside.is_empty()
        && inside
            .split('/')
            .all(|component| !matches!(component, "" | "." | ".."));
    if plain {
        Ok(inside)
    } else {
        Err(not_a_target_path())
    }
}

fn split(path: &str) -> io::Result<(String, String)> {
    let inside = relative(path)?;
    Ok(match inside.rsplit_once('/') {
        Some((parent, name)) => (parent.to_owned(), name.to_owned()),
        None => (String::new(), inside.to_owned()),
    })
}

fn not_a_target_path() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "not an absolute path of plain components",
    )
}

fn reads_back_differently() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "reads back differently from what was written",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_must_be_absolute_and_plain() {
        assert!(relative("/etc/fstab").is_ok());
        assert!(relative("etc/fstab").is_err());
        assert!(relative("/etc/../root").is_err());
        assert!(relative("/etc//fstab").is_err());
        assert!(relative("/").is_err());
    }

    #[test]
    fn a_file_under_a_missing_folder_is_already_absent() {
        let root = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let absent = TargetEntry::Absent {
            path: "/var/lib/nothing-here/file".to_owned(),
        };
        assert!(place_all(root.path(), &[absent]).is_ok());
    }

    #[test]
    fn a_top_level_name_has_the_root_as_parent() {
        assert_eq!(
            split("/swapfile").unwrap(),
            (String::new(), "swapfile".to_owned())
        );
    }
}
