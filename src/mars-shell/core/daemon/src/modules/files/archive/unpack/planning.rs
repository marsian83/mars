use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fs::{CWD, RenameFlags};
use rustix::io::Errno;

use super::super::super::mime::MimeDb;
use super::super::path::{Inside, split};
use super::runs::Run;
use super::{Copied, PRIVATE, Unpack};
use crate::mailbox::CmdError;
use crate::util::fingerprint::Fingerprint;

const WRITE_BITS: u32 = 0o222;
const STAGING_PREFIX: &str = ".unpacking-";

static STAGINGS: AtomicU64 = AtomicU64::new(0);

pub(super) struct Planned {
    pub(super) inside: Inside,
    pub(super) archive_size: u64,
    pub(super) folder: PathBuf,
    pub(super) staging: Option<PathBuf>,
}

impl Planned {
    pub(super) fn target(&self) -> PathBuf {
        self.folder.join(&self.inside.inner)
    }

    pub(super) fn copied(&self) -> Copied {
        Copied {
            path: self.target(),
            folder: self.folder.clone(),
            archive: self.inside.archive.clone(),
        }
    }
}

fn private_folder(path: &Path, recursive: bool) -> Result<(), CmdError> {
    fs::DirBuilder::new()
        .recursive(recursive)
        .mode(PRIVATE)
        .create(path)
        .map_err(|error| CmdError::new("failed", error.to_string()))
}

pub(super) fn planned(
    path: &Path,
    mime: &MimeDb,
    run: &Run,
    spill: Option<&Run>,
) -> Result<Planned, Unpack> {
    let inside = split(path, mime)
        .filter(|inside| !inside.inner.is_empty())
        .ok_or_else(|| {
            CmdError::not_found(format!("{} isn't inside an archive", path.display()))
        })?;
    let archive = Fingerprint::read_through_links(&inside.archive)
        .map_err(|error| CmdError::not_found(io::Error::from(error).to_string()))?;
    let identity = archive.to_string();
    if let Some(folder) = spill.and_then(|disk| disk.folder_holding(&identity, &inside.inner)) {
        return Ok(Planned {
            inside,
            archive_size: archive.size(),
            folder,
            staging: None,
        });
    }
    let root = run.folder().map_err(Unpack::NoRoom)?;
    let folder = root.join(identity);
    match fs::DirBuilder::new().mode(PRIVATE).create(&folder) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => {
            return Err(CmdError::new("failed", error.to_string()).into());
        }
        _ => {}
    }
    let mut plan = Planned {
        inside,
        archive_size: archive.size(),
        folder,
        staging: None,
    };
    if plan.target().symlink_metadata().is_err() {
        plan.staging = Some(fresh_staging(&root)?);
    }
    Ok(plan)
}

fn fresh_staging(root: &Path) -> Result<PathBuf, CmdError> {
    loop {
        let number = STAGINGS.fetch_add(1, Ordering::Relaxed);
        let staging = root.join(format!("{STAGING_PREFIX}{number}"));
        match fs::DirBuilder::new().mode(PRIVATE).create(&staging) {
            Ok(()) => return Ok(staging),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(CmdError::new("failed", error.to_string())),
        }
    }
}

pub(super) fn placed(plan: &Planned, staging: &Path) -> Result<(), CmdError> {
    let target = plan.target();
    if target.symlink_metadata().is_ok() {
        return Ok(());
    }
    let unpacked = staging.join(&plan.inside.inner);
    read_only(&unpacked);
    if let Some(parent) = target.parent() {
        private_folder(parent, true)?;
    }
    match rustix::fs::renameat_with(CWD, &unpacked, CWD, &target, RenameFlags::NOREPLACE) {
        Ok(()) | Err(Errno::EXIST) => Ok(()),
        Err(error) => Err(CmdError::new("failed", error.to_string())),
    }
}

fn read_only(path: &Path) {
    let Ok(meta) = path.symlink_metadata() else {
        return;
    };
    if meta.is_file() {
        let mode = meta.permissions().mode() & !WRITE_BITS;
        if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(mode)) {
            log::debug!("files: {} stays writable: {error}", path.display());
        }
    }
}
