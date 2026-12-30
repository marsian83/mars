use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{AtFlags, Dir, Mode, OFlags, ResolveFlags, Stat};
use rustix::io::Errno;

use crate::util::tree_walk::is_link;
pub(super) use crate::util::tree_walk::{file_type, is_folder};

pub(super) const MADE_FOLDER: u32 = 0o777;

const FOLDER_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);

const UNDER_TOP: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_MAGICLINKS)
    .union(ResolveFlags::NO_XDEV);

const RESOLVE_TRIES: usize = 8;

pub(super) struct Folder {
    fd: OwnedFd,
    pub path: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Missing {
    Fail,
    Make,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(super) struct Identity {
    pub device: u64,
    pub inode: u64,
}

impl Identity {
    #[must_use]
    pub(super) fn of(stat: &Stat) -> Identity {
        Identity {
            device: stat.st_dev,
            inode: stat.st_ino,
        }
    }
}

impl Folder {
    pub(super) fn open(path: &Path) -> Result<Folder, Errno> {
        let fd = rustix::fs::open(path, FOLDER_FLAGS, Mode::empty())?;
        Ok(Folder {
            fd,
            path: path.to_path_buf(),
        })
    }

    pub(super) fn holding(entry: &Path) -> Result<(Folder, OsString), Errno> {
        let (Some(parent), Some(name)) = (entry.parent(), entry.file_name()) else {
            return Err(Errno::INVAL);
        };
        Ok((Folder::open(parent)?, name.to_os_string()))
    }

    pub(super) fn child(&self, name: &OsStr) -> Result<Folder, Errno> {
        let fd = rustix::fs::openat(
            &self.fd,
            name,
            FOLDER_FLAGS | OFlags::NOFOLLOW,
            Mode::empty(),
        )?;
        Ok(Folder {
            fd,
            path: self.path.join(name),
        })
    }

    pub(super) fn beneath(self, below: &Path, missing: Missing) -> Result<Folder, Errno> {
        let parts = normal_parts(below)?;
        match self.resolved_beneath(&parts, missing) {
            Ok(reached) => Ok(reached.unwrap_or(self)),
            Err(Errno::NOSYS) => self.walked_without_links(&parts, missing),
            Err(error) => Err(error),
        }
    }

    fn resolved_beneath(
        &self,
        parts: &[&OsStr],
        missing: Missing,
    ) -> Result<Option<Folder>, Errno> {
        let mut so_far = PathBuf::new();
        let mut folder: Option<Folder> = None;
        for name in parts {
            let before = folder.as_ref().unwrap_or(self);
            so_far.push(name);
            let opened = match self.within(&so_far) {
                Err(Errno::NOENT) if missing == Missing::Make => {
                    before.made(name).and_then(|()| self.within(&so_far))
                }
                other => other,
            };
            folder = Some(opened.map_err(|error| before.link_or(name, error))?);
        }
        Ok(folder)
    }

    fn within(&self, below: &Path) -> Result<Folder, Errno> {
        let mut tries = 1;
        let fd = loop {
            match rustix::fs::openat2(&self.fd, below, FOLDER_FLAGS, Mode::empty(), UNDER_TOP) {
                Err(Errno::AGAIN) if tries < RESOLVE_TRIES => tries += 1,
                opened => break opened?,
            }
        };
        Ok(Folder {
            fd,
            path: self.path.join(below),
        })
    }

    fn walked_without_links(self, parts: &[&OsStr], missing: Missing) -> Result<Folder, Errno> {
        let device = self.stat()?.st_dev;
        let mut folder = self;
        for name in parts {
            folder = folder.entered(name, missing)?;
            if folder.stat()?.st_dev != device {
                return Err(Errno::LOOP);
            }
        }
        Ok(folder)
    }

    fn entered(&self, name: &OsStr, missing: Missing) -> Result<Folder, Errno> {
        let opened = match self.child(name) {
            Err(Errno::NOENT) if missing == Missing::Make => {
                self.made(name).and_then(|()| self.child(name))
            }
            other => other,
        };
        opened.map_err(|error| self.link_or(name, error))
    }

    fn made(&self, name: &OsStr) -> Result<(), Errno> {
        match rustix::fs::mkdirat(&self.fd, name, Mode::from_raw_mode(MADE_FOLDER)) {
            Ok(()) | Err(Errno::EXIST) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn link_or(&self, name: &OsStr, error: Errno) -> Errno {
        match error {
            Errno::XDEV => Errno::LOOP,
            Errno::NOTDIR | Errno::NOENT if self.is_link(name) => Errno::LOOP,
            other => other,
        }
    }

    fn is_link(&self, name: &OsStr) -> bool {
        self.stat_of(name).is_ok_and(|stat| is_link(&stat))
    }

    pub(super) fn parent(&self) -> Result<Folder, Errno> {
        let fd = rustix::fs::openat(&self.fd, "..", FOLDER_FLAGS, Mode::empty())?;
        let path = self.path.parent().unwrap_or(&self.path).to_path_buf();
        Ok(Folder { fd, path })
    }

    pub(super) fn stat_of(&self, name: &OsStr) -> Result<Stat, Errno> {
        rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW)
    }

    pub(super) fn lacks(&self, name: &OsStr) -> bool {
        matches!(self.stat_of(name), Err(Errno::NOENT))
    }

    pub(super) fn stat(&self) -> Result<Stat, Errno> {
        rustix::fs::fstat(&self.fd)
    }

    pub(super) fn names(&self) -> Result<Vec<OsString>, Errno> {
        let mut names = Vec::new();
        for entry in Dir::read_from(&self.fd)? {
            let name = OsStr::from_bytes(entry?.file_name().to_bytes()).to_os_string();
            if name != "." && name != ".." {
                names.push(name);
            }
        }
        Ok(names)
    }

    #[must_use]
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub(super) fn path_of(&self, name: &OsStr) -> PathBuf {
        self.path.join(name)
    }
}

impl AsFd for Folder {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

fn normal_parts(below: &Path) -> Result<Vec<&OsStr>, Errno> {
    below
        .components()
        .map(|part| match part {
            Component::Normal(name) => Ok(name),
            _ => Err(Errno::INVAL),
        })
        .collect()
}

#[must_use]
pub(super) fn size_of(stat: &Stat) -> u64 {
    u64::try_from(stat.st_size).unwrap_or_default()
}
