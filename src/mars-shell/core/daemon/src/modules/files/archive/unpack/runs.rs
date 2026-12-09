use std::fs;
use std::io::{self, ErrorKind};
use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::fs::{CWD, FileType, FlockOperation, Mode, OFlags, RenameFlags};
use rustix::io::Errno;

use super::PRIVATE;
use crate::mailbox::CmdError;
use crate::options::{Options, Profile};
use crate::util::xdg;

const PRIVATE_FILE: u32 = 0o600;
pub(in super::super) const LARGEST_IN_MEMORY: u64 = 64 * 1024 * 1024;
const COPIES: &str = "files/archives";
const STARTING_PREFIX: &str = ".starting-";
const RUN_LOCK: &str = "lock";
const UNHELD_RUN_LOCK: &str = "lock.new";

static RUNS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub(crate) struct CopyRoots {
    pub(super) in_memory: Run,
    pub(super) on_disk: Run,
}

#[derive(Clone, Debug)]
pub(crate) struct Run {
    copies: PathBuf,
    pub(super) cap: Option<u64>,
    swept: Arc<OnceLock<()>>,
    claimed: Arc<Mutex<Option<Claimed>>>,
}

#[derive(Debug)]
struct Claimed {
    folder: PathBuf,
    _lock: OwnedFd,
}

impl CopyRoots {
    #[must_use]
    pub(crate) fn of(opts: &Options) -> CopyRoots {
        let (memory, disk) = match opts.profile {
            Profile::Live => (xdg::runtime().join("mars"), xdg::cache().join("mars")),
            _ => (opts.dir.join("memory"), opts.dir.join("disk")),
        };
        CopyRoots::under(&memory, &disk)
    }

    #[must_use]
    pub(crate) fn under(memory: &Path, disk: &Path) -> CopyRoots {
        CopyRoots::with_memory_cap(memory, disk, LARGEST_IN_MEMORY)
    }

    #[must_use]
    pub(in super::super) fn with_memory_cap(memory: &Path, disk: &Path, cap: u64) -> CopyRoots {
        CopyRoots {
            in_memory: Run::under(memory, Some(cap)),
            on_disk: Run::under(disk, None),
        }
    }

    #[must_use]
    pub(crate) fn for_size(&self, size: Option<u64>) -> &Run {
        if size.is_some_and(|size| self.in_memory.cap.is_some_and(|cap| size <= cap)) {
            &self.in_memory
        } else {
            &self.on_disk
        }
    }

    pub(crate) fn sweep_earlier_runs(&self) {
        let roots = self.clone();
        std::thread::spawn(move || roots.remove_earlier_runs());
    }

    pub(in super::super) fn remove_earlier_runs(&self) {
        for run in [&self.in_memory, &self.on_disk] {
            run.swept();
        }
    }
}

impl Run {
    fn under(base: &Path, cap: Option<u64>) -> Run {
        Run {
            copies: base.join(COPIES),
            cap,
            swept: Arc::new(OnceLock::new()),
            claimed: Arc::new(Mutex::new(None)),
        }
    }

    fn swept(&self) {
        self.swept
            .get_or_init(|| remove_abandoned_runs(&self.copies));
    }

    fn claimed(&self) -> std::sync::MutexGuard<'_, Option<Claimed>> {
        self.claimed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(in super::super) fn folder(&self) -> Result<PathBuf, CmdError> {
        self.swept();
        let mut held = self.claimed();
        if let Some(run) = held.as_ref() {
            return Ok(run.folder.clone());
        }
        let run = claimed(&self.copies).map_err(|error| {
            log::warn!(
                "files: no copy folder in {}: {error}",
                self.copies.display()
            );
            CmdError::new("failed", "There's no room to unpack into".to_string())
        })?;
        let folder = run.folder.clone();
        *held = Some(run);
        Ok(folder)
    }

    pub(super) fn folder_holding(&self, identity: &str, inner: &str) -> Option<PathBuf> {
        let folder = self.claimed().as_ref()?.folder.join(identity);
        folder
            .join(inner)
            .symlink_metadata()
            .is_ok()
            .then_some(folder)
    }
}

fn claimed(copies: &Path) -> io::Result<Claimed> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(PRIVATE)
        .create(copies)?;
    let name = run_name();
    let starting = copies.join(format!("{STARTING_PREFIX}{name}"));
    fs::DirBuilder::new().mode(PRIVATE).create(&starting)?;
    let held = locked_run(&starting).and_then(|lock| {
        let folder = copies.join(&name);
        rustix::fs::renameat_with(CWD, &starting, CWD, &folder, RenameFlags::NOREPLACE)?;
        Ok(Claimed {
            folder,
            _lock: lock,
        })
    });
    if held.is_err() {
        remove_folder(&starting);
    }
    held
}

fn run_name() -> String {
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let number = RUNS.fetch_add(1, Ordering::Relaxed);
    format!("{}-{started}-{number}", std::process::id())
}

fn locked_run(folder: &Path) -> io::Result<OwnedFd> {
    let unheld = folder.join(UNHELD_RUN_LOCK);
    let lock = rustix::fs::open(
        &unheld,
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
        Mode::from_raw_mode(PRIVATE_FILE),
    )?;
    rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
    rustix::fs::renameat_with(
        CWD,
        &unheld,
        CWD,
        folder.join(RUN_LOCK),
        RenameFlags::NOREPLACE,
    )?;
    Ok(lock)
}

fn remove_abandoned_runs(copies: &Path) {
    let Ok(runs) = fs::read_dir(copies) else {
        return;
    };
    for run in runs.flatten() {
        let is_folder = run.file_type().is_ok_and(|kind| kind.is_dir());
        if is_folder && is_abandoned(&run.path()) {
            remove_folder(&run.path());
        }
    }
}

fn is_abandoned(run: &Path) -> bool {
    let starting = run
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(STARTING_PREFIX));
    match rustix::fs::open(
        run.join(RUN_LOCK),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(lock) => {
            is_regular_file(&lock)
                && rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive).is_ok()
        }
        Err(Errno::NOENT) => !starting,
        Err(_) => false,
    }
}

fn is_regular_file(file: &OwnedFd) -> bool {
    rustix::fs::fstat(file)
        .is_ok_and(|found| FileType::from_raw_mode(found.st_mode) == FileType::RegularFile)
}

pub(super) fn remove_if_empty(folder: &Path) {
    if let Err(error) = fs::remove_dir(folder) {
        log::debug!("files: {} stays: {error}", folder.display());
    }
}

pub(crate) fn remove_folder(folder: &Path) {
    match fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => log::debug!("files: {} stays: {error}", folder.display()),
    }
}
