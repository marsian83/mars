use std::ffi::{CStr, CString, OsStr};
use std::ops::ControlFlow;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

pub const FOLDER_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mounts {
    StayOnDevice,
    Cross,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Descend {
    Into,
    Past,
}

pub struct Entry<'walk> {
    pub folder: BorrowedFd<'walk>,
    pub folder_path: &'walk Path,
    pub name: &'walk CStr,
    pub stat: &'walk Stat,
    pub depth: usize,
    pub on_other_device: bool,
}

impl Entry<'_> {
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.folder_path
            .join(OsStr::from_bytes(self.name.to_bytes()))
    }

    #[must_use]
    pub fn is_folder(&self) -> bool {
        is_folder(self.stat)
    }
}

pub trait TreeVisitor {
    type Stop;

    fn entered(&mut self, entry: &Entry<'_>) -> ControlFlow<Self::Stop, Descend>;

    fn unreadable(&mut self, path: &Path);

    fn avoids(&mut self, _folder: &Path, _name: &CStr) -> bool {
        false
    }

    fn left(&mut self, _folder: &Entry<'_>) -> ControlFlow<Self::Stop> {
        ControlFlow::Continue(())
    }
}

#[must_use]
pub fn file_type(stat: &Stat) -> FileType {
    FileType::from_raw_mode(stat.st_mode)
}

#[must_use]
pub fn is_folder(stat: &Stat) -> bool {
    file_type(stat) == FileType::Directory
}

#[must_use]
pub fn is_link(stat: &Stat) -> bool {
    file_type(stat) == FileType::Symlink
}

#[must_use]
pub fn same_entry(fd: impl AsFd, stat: &Stat) -> bool {
    rustix::fs::fstat(fd)
        .is_ok_and(|opened| (opened.st_dev, opened.st_ino) == (stat.st_dev, stat.st_ino))
}

pub(super) fn open_folder(
    parent: BorrowedFd<'_>,
    name: &CStr,
    stat: &Stat,
) -> Result<OwnedFd, Errno> {
    let fd = rustix::fs::openat(parent, name, FOLDER_FLAGS, Mode::empty())?;
    if same_entry(&fd, stat) {
        Ok(fd)
    } else {
        Err(Errno::STALE)
    }
}

pub(super) fn names_in(folder: BorrowedFd<'_>) -> Option<Vec<CString>> {
    let mut names = Vec::new();
    for entry in Dir::read_from(folder).ok()? {
        let name = entry.ok()?.file_name().to_owned();
        if name.as_bytes() != b"." && name.as_bytes() != b".." {
            names.push(name);
        }
    }
    Some(names)
}

pub fn walk_inside<V: TreeVisitor>(
    folder: BorrowedFd<'_>,
    folder_path: &Path,
    mounts: Mounts,
    visitor: &mut V,
) -> ControlFlow<V::Stop> {
    let Ok(device) = rustix::fs::fstat(folder).map(|stat| stat.st_dev) else {
        visitor.unreadable(folder_path);
        return ControlFlow::Continue(());
    };
    Walk {
        device,
        mounts,
        visitor,
    }
    .folder(folder, folder_path, 0)
}

struct Walk<'run, V> {
    device: u64,
    mounts: Mounts,
    visitor: &'run mut V,
}

impl<V: TreeVisitor> Walk<'_, V> {
    fn folder(&mut self, fd: BorrowedFd<'_>, path: &Path, depth: usize) -> ControlFlow<V::Stop> {
        let Some(names) = names_in(fd) else {
            self.visitor.unreadable(path);
            return ControlFlow::Continue(());
        };
        for name in names {
            if self.visitor.avoids(path, &name) {
                continue;
            }
            let stat = match rustix::fs::statat(fd, name.as_c_str(), AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(Errno::NOENT) => continue,
                Err(_) => {
                    self.visitor
                        .unreadable(&path.join(OsStr::from_bytes(name.as_bytes())));
                    continue;
                }
            };
            let entry = Entry {
                folder: fd,
                folder_path: path,
                name: &name,
                stat: &stat,
                depth,
                on_other_device: stat.st_dev != self.device,
            };
            if self.visitor.entered(&entry)? == Descend::Into && self.enters(&entry) {
                self.subfolder(&entry)?;
                self.visitor.left(&entry)?;
            }
        }
        ControlFlow::Continue(())
    }

    fn enters(&self, entry: &Entry<'_>) -> bool {
        entry.is_folder() && (self.mounts == Mounts::Cross || !entry.on_other_device)
    }

    fn subfolder(&mut self, entry: &Entry<'_>) -> ControlFlow<V::Stop> {
        let path = entry.path();
        match open_folder(entry.folder, entry.name, entry.stat) {
            Ok(child) => self.folder(child.as_fd(), &path, entry.depth + 1),
            Err(Errno::NOENT) => ControlFlow::Continue(()),
            Err(_) => {
                self.visitor.unreadable(&path);
                ControlFlow::Continue(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    #[derive(Default)]
    struct Seen {
        entered: Vec<String>,
        left: Vec<String>,
        stop_after: Option<usize>,
    }

    impl TreeVisitor for Seen {
        type Stop = ();

        fn entered(&mut self, entry: &Entry<'_>) -> ControlFlow<(), Descend> {
            if self.stop_after == Some(self.entered.len()) {
                return ControlFlow::Break(());
            }
            self.entered.push(entry.name.to_string_lossy().into_owned());
            ControlFlow::Continue(Descend::Into)
        }

        fn unreadable(&mut self, _path: &Path) {}

        fn left(&mut self, folder: &Entry<'_>) -> ControlFlow<()> {
            self.left.push(folder.name.to_string_lossy().into_owned());
            ControlFlow::Continue(())
        }
    }

    fn tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mars-walk-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/leaf"), "x").unwrap();
        symlink(&root, root.join("a/back")).unwrap();
        root
    }

    fn walked(root: &Path, visitor: &mut Seen) -> ControlFlow<()> {
        let fd = rustix::fs::open(root, FOLDER_FLAGS, Mode::empty()).unwrap();
        walk_inside(fd.as_fd(), root, Mounts::StayOnDevice, visitor)
    }

    #[test]
    fn links_are_entries_never_followed_and_folders_are_left_after_their_contents() {
        let root = tree("order");
        let mut seen = Seen::default();
        assert!(walked(&root, &mut seen).is_continue());
        let mut entered = seen.entered.clone();
        entered.sort();
        assert_eq!(entered, ["a", "b", "back", "leaf"]);
        assert_eq!(seen.left, ["b", "a"]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_break_ends_the_walk_at_once() {
        let root = tree("break");
        let mut seen = Seen {
            stop_after: Some(2),
            ..Seen::default()
        };
        assert!(walked(&root, &mut seen).is_break());
        assert_eq!(seen.entered.len(), 2);
        fs::remove_dir_all(&root).ok();
    }
}
