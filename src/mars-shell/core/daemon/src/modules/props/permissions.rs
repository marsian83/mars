use std::ffi::CStr;
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};

use rustix::fs::{Gid, Mode, OFlags, Stat};
use rustix::io::Errno;

use super::access::ItemKind;
use super::ownership::Ownership;
use super::request::{Change, Request};
use crate::mailbox::CmdError;
use crate::util::fingerprint::Fingerprint;
use crate::util::tree_walk::{FOLDER_FLAGS, is_link};

const HANDLE_FLAGS: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const MODE_BITS: u32 = 0o7777;

#[derive(Debug, Default)]
pub(super) struct Outcome {
    pub changed: u64,
    pub skipped: u64,
    pub failed: u64,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Before {
    pub mode: u32,
    pub gid: u32,
}

impl Before {
    #[must_use]
    pub(crate) fn of(stat: &Stat) -> Before {
        Before {
            mode: stat.st_mode & MODE_BITS,
            gid: stat.st_gid,
        }
    }
}

pub(crate) struct Handle {
    fd: OwnedFd,
    pub stat: Stat,
    pub path: PathBuf,
}

impl Handle {
    pub(crate) fn at_path(path: &Path) -> Result<Handle, Errno> {
        let fd = rustix::fs::open(path, HANDLE_FLAGS, Mode::empty())?;
        let stat = rustix::fs::fstat(&fd)?;
        Ok(Handle {
            fd,
            stat,
            path: path.to_path_buf(),
        })
    }

    pub(crate) fn beside(
        folder: BorrowedFd<'_>,
        name: &CStr,
        path: PathBuf,
    ) -> Result<Handle, Errno> {
        let fd = rustix::fs::openat(folder, name, HANDLE_FLAGS, Mode::empty())?;
        let stat = rustix::fs::fstat(&fd)?;
        Ok(Handle { fd, stat, path })
    }

    #[must_use]
    pub(crate) fn before(&self) -> Before {
        Before::of(&self.stat)
    }

    pub(crate) fn opened_folder(&self) -> Result<OwnedFd, Errno> {
        rustix::fs::openat(&self.fd, c".", FOLDER_FLAGS, Mode::empty())
    }

    fn through_proc(&self) -> String {
        format!("/proc/self/fd/{}", self.fd.as_raw_fd())
    }

    pub(crate) fn set(&self, mode: u32, gid: Option<u32>) -> Result<(), Errno> {
        if let Some(gid) = gid {
            let group = Gid::from_raw(gid);
            rustix::fs::chown(self.through_proc().as_str(), None, Some(group))?;
        }
        rustix::fs::chmod(self.through_proc().as_str(), Mode::from_raw_mode(mode))
    }

    pub(crate) fn print(&self) -> Result<Fingerprint, Errno> {
        Fingerprint::of_open(&self.fd)
    }

    pub(crate) fn put_back(&self, before: Before) -> Result<(), Errno> {
        let gid = Some(before.gid).filter(|gid| *gid != self.stat.st_gid);
        self.set(before.mode, gid)
    }
}

pub(crate) struct Roots {
    pub handles: Vec<Handle>,
    pub links: u64,
}

fn failed(path: &Path, errno: Errno) -> CmdError {
    let code = if errno == Errno::NOENT {
        "not_found"
    } else {
        "failed"
    };
    CmdError::new(code, format!("{}: {errno}", path.display()))
}

pub(crate) fn roots(request: &Request, ownership: &Ownership) -> Result<Roots, CmdError> {
    if let Some(gid) = request.group
        && !ownership.is_in_group(gid)
    {
        return Err(CmdError::denied(
            "that group is not one of yours: only root changes it to another".to_string(),
        ));
    }
    let mut roots = Roots {
        handles: Vec::new(),
        links: 0,
    };
    for path in &request.paths {
        let handle = Handle::at_path(path).map_err(|errno| failed(path, errno))?;
        if is_link(&handle.stat) {
            roots.links += 1;
        } else if matches!(request.change, Some(Change::Runnable(_)))
            && ItemKind::of(handle.stat.st_mode) == ItemKind::Folder
        {
            return Err(CmdError::bad_request(format!(
                "runnable: {} is a folder, which is opened through its execute bits",
                path.display()
            )));
        } else if ownership.owns(handle.stat.st_uid) {
            roots.handles.push(handle);
        } else {
            return Err(CmdError::denied(format!(
                "{} is not yours: changing it needs root",
                path.display()
            )));
        }
    }
    Ok(roots)
}

pub(crate) fn changed(handle: &Handle, request: &Request) -> Result<Option<Before>, Errno> {
    let before = handle.before();
    let wanted = request.wanted(&handle.stat);
    let new_group = request.group.filter(|gid| *gid != handle.stat.st_gid);
    if wanted == before.mode && new_group.is_none() {
        return Ok(None);
    }
    handle.set(wanted, new_group).map(|()| Some(before))
}

pub(super) fn apply(request: &Request, ownership: &Ownership) -> Result<Outcome, CmdError> {
    let roots = roots(request, ownership)?;
    let mut outcome = Outcome {
        skipped: roots.links,
        ..Outcome::default()
    };
    for handle in &roots.handles {
        match changed(handle, request) {
            Ok(Some(_)) => outcome.changed += 1,
            Ok(None) => {}
            Err(errno) => {
                outcome.failed += 1;
                outcome
                    .error
                    .get_or_insert_with(|| format!("{}: {errno}", handle.path.display()));
            }
        }
    }
    Ok(outcome)
}
