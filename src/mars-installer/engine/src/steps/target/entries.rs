use std::fs::File;
use std::io;
use std::io::Read;
use std::io::Seek;
use std::io::Write;
use std::os::fd::AsFd;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::path::PathBuf;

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
const COMPARE_CHUNK_BYTES: usize = 1 << 20;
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
    Copy {
        path: String,
        from: PathBuf,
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
            | Self::Copy { path, .. }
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
        TargetEntry::Copy { path, from, access } => place_copy(root, path, from, *access),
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
    place_written(
        root,
        path,
        access,
        |file| file.write_all(contents),
        |placed| Ok(read_to_end(placed)? == contents),
    )
}

fn place_copy(root: &OwnedFd, path: &str, from: &Path, access: Access) -> io::Result<()> {
    let source = File::from(rustix::fs::open(
        from,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    place_written(
        root,
        path,
        access,
        |file| io::copy(&mut &source, file).map(drop),
        |placed| {
            (&source).rewind()?;
            same_bytes(&source, &placed)
        },
    )
}

fn place_written(
    root: &OwnedFd,
    path: &str,
    access: Access,
    write: impl FnOnce(&mut File) -> io::Result<()>,
    reads_back: impl FnOnce(File) -> io::Result<bool>,
) -> io::Result<()> {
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
    write(&mut file)?;
    set_access(&file, access)?;
    file.sync_all()?;
    rustix::fs::renameat(&dir, temporary.as_str(), &dir, name.as_str())?;
    rustix::fs::fsync(&dir)?;
    if !reads_back(open_file(&dir, &name)?)? {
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
    read_to_end(open_file(dir, name)?)
}

fn open_file(dir: &OwnedFd, name: &str) -> io::Result<File> {
    let opened = rustix::fs::openat2(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
        STAY_INSIDE,
    )?;
    Ok(File::from(opened))
}

fn read_to_end(mut file: File) -> io::Result<Vec<u8>> {
    let mut contents = Vec::new();
    file.read_to_end(&mut contents)?;
    Ok(contents)
}

fn same_bytes(mut first: impl Read, mut second: impl Read) -> io::Result<bool> {
    let mut first_chunk = vec![0; COMPARE_CHUNK_BYTES];
    let mut second_chunk = vec![0; COMPARE_CHUNK_BYTES];
    loop {
        let read = read_up_to(&mut first, &mut first_chunk)?;
        if read_up_to(&mut second, &mut second_chunk)? != read {
            return Ok(false);
        }
        if read == 0 {
            return Ok(true);
        }
        if first_chunk[..read] != second_chunk[..read] {
            return Ok(false);
        }
    }
}

fn read_up_to(file: &mut impl Read, chunk: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < chunk.len() {
        match file.read(&mut chunk[filled..])? {
            0 => break,
            read => filled += read,
        }
    }
    Ok(filled)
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
    fn a_copied_file_has_the_source_bytes_and_the_owner_asked_for() {
        let host = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let root = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let source = host.path().join("model.onnx");
        let contents: Vec<u8> = (0..=u8::MAX)
            .cycle()
            .take(3 * COMPARE_CHUNK_BYTES + 7)
            .collect();
        std::fs::write(&source, &contents).expect("the scratch folder is writable");
        let owner = Owner {
            uid: rustix::process::getuid().as_raw(),
            gid: rustix::process::getgid().as_raw(),
        };
        let access = Access::Exact { mode: 0o644, owner };
        let entries = [
            TargetEntry::Directory {
                path: "/home/alice/models".to_owned(),
                access: Access::Exact { mode: 0o755, owner },
            },
            TargetEntry::Copy {
                path: "/home/alice/models/model.onnx".to_owned(),
                from: source,
                access,
            },
        ];
        place_all(root.path(), &entries).expect("the copy is placed");
        let copied = std::fs::read(root.path().join("home/alice/models/model.onnx"))
            .expect("the copy is there");
        assert_eq!(copied, contents);
    }

    #[test]
    fn a_missing_or_linked_source_places_nothing() {
        let host = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let root = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let real = host.path().join("real.onnx");
        std::fs::write(&real, b"weights").expect("the scratch folder is writable");
        let linked = host.path().join("linked.onnx");
        std::os::unix::fs::symlink(&real, &linked).expect("the scratch folder takes links");
        std::fs::create_dir(root.path().join("models")).expect("the scratch root is writable");
        for from in [host.path().join("missing.onnx"), linked] {
            let entry = TargetEntry::Copy {
                path: "/models/model.onnx".to_owned(),
                from,
                access: Access::Exact {
                    mode: 0o644,
                    owner: Owner {
                        uid: rustix::process::getuid().as_raw(),
                        gid: rustix::process::getgid().as_raw(),
                    },
                },
            };
            assert!(place_all(root.path(), &[entry]).is_err());
            let left = std::fs::read_dir(root.path().join("models"))
                .expect("the folder is still there")
                .count();
            assert_eq!(left, 0);
        }
    }

    #[test]
    fn files_of_other_lengths_or_bytes_are_not_the_same() {
        let host = tempfile::TempDir::new().expect("a temporary folder is always made in tests");
        let file = |name: &str, contents: &[u8]| {
            let path = host.path().join(name);
            std::fs::write(&path, contents).expect("the scratch folder is writable");
            File::open(path).expect("the file was just written")
        };
        assert!(same_bytes(file("a", b"abc"), file("b", b"abc")).unwrap());
        assert!(!same_bytes(file("c", b"abc"), file("d", b"abcd")).unwrap());
        assert!(!same_bytes(file("e", b"abc"), file("f", b"abd")).unwrap());
        assert!(same_bytes(file("g", b""), file("h", b"")).unwrap());
    }

    #[test]
    fn a_top_level_name_has_the_root_as_parent() {
        assert_eq!(
            split("/swapfile").unwrap(),
            (String::new(), "swapfile".to_owned())
        );
    }
}
