use std::ffi::{CStr, CString, OsStr, OsString};
use std::io::Read;
use std::os::fd::BorrowedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use rustix::fs::{Mode, OFlags};

use super::slots::Slot;

pub(super) const UNTOUCHED_SECONDS: i64 = 30 * 24 * 60 * 60;
const TAG_FILE: &CStr = c"CACHEDIR.TAG";
const A_SEARCH_TAKES: i64 = 60 * 60;
const A_WEEKLY_PROGRAM_RAN_AGAIN: i64 = 8 * 24 * 60 * 60;
const NEVER_READ_TO_RUN: [&[u8]; 7] = [
    b".md",
    b".mdx",
    b".o",
    b".pyi",
    b".rlib",
    b".rmeta",
    b".timestamp",
];
const TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
const NODE_LOCKS: [&CStr; 6] = [
    c"package-lock.json",
    c"npm-shrinkwrap.json",
    c"yarn.lock",
    c"pnpm-lock.yaml",
    c"bun.lock",
    c"bun.lockb",
];
const PYTHON_LOCKS: [&CStr; 5] = [
    c"uv.lock",
    c"poetry.lock",
    c"pdm.lock",
    c"pylock.toml",
    c"Pipfile.lock",
];
const CACHES_OF_TOOLS: [&str; 3] = [".mypy_cache", ".pytest_cache", ".ruff_cache"];
const LEFT_BY_CARGO: &CStr = c".rustc_info.json";
const SAVED_BY_APPS: &CStr = c"var";
const SAVED_MEASUREMENTS: &CStr = c"criterion";
const CONTAINER_FILES: [&CStr; 7] = [
    c"Dockerfile",
    c"Containerfile",
    c"compose.yaml",
    c"compose.yml",
    c"docker-compose.yaml",
    c"docker-compose.yml",
    c".devcontainer",
];

#[derive(Debug)]
pub(super) struct Trail {
    above: Option<Arc<Trail>>,
    name: OsString,
}

impl Trail {
    #[must_use]
    pub(super) fn starting_at(path: &Path) -> Arc<Trail> {
        Arc::new(Trail {
            above: None,
            name: path.as_os_str().to_os_string(),
        })
    }

    #[must_use]
    pub(super) fn down_to(self: &Arc<Trail>, name: &CStr) -> Arc<Trail> {
        Arc::new(Trail {
            above: Some(Arc::clone(self)),
            name: OsStr::from_bytes(name.to_bytes()).to_os_string(),
        })
    }

    #[must_use]
    pub(super) fn path(&self) -> PathBuf {
        match &self.above {
            Some(above) => above.path().join(&self.name),
            None => PathBuf::from(&self.name),
        }
    }

    #[must_use]
    pub(super) fn name(&self) -> String {
        let last = Path::new(&self.name).file_name().unwrap_or(&self.name);
        last.to_string_lossy().into_owned()
    }
}

#[derive(Debug)]
pub(super) struct Project {
    pub(super) folder: Arc<Trail>,
    changed: AtomicI64,
    not_all_seen: AtomicBool,
    runs_in_containers: AtomicBool,
}

impl Project {
    #[must_use]
    pub(super) fn in_folder(folder: &Arc<Trail>) -> Arc<Project> {
        Arc::new(Project {
            folder: Arc::clone(folder),
            changed: AtomicI64::new(0),
            not_all_seen: AtomicBool::new(false),
            runs_in_containers: AtomicBool::new(false),
        })
    }

    pub(super) fn touched(&self, at: i64) {
        self.changed.fetch_max(at, Ordering::Relaxed);
    }

    pub(super) fn has_places_nobody_could_read(&self) {
        self.not_all_seen.store(true, Ordering::Relaxed);
    }

    pub(super) fn has_files_for_containers(&self) {
        self.runs_in_containers.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub(super) fn may_run_in_containers(&self) -> bool {
        self.runs_in_containers.load(Ordering::Relaxed)
    }

    #[must_use]
    pub(super) fn is_untouched(&self, now: i64) -> bool {
        !self.not_all_seen.load(Ordering::Relaxed)
            && now - self.changed.load(Ordering::Relaxed) > UNTOUCHED_SECONDS
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum BuildKind {
    Rust,
    Node,
    Python,
}

#[derive(Clone, Copy, Debug, Default)]
struct Lists {
    rust: bool,
    node: bool,
    python: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Beside {
    lists: Lists,
    pub(super) containers: bool,
    pub(super) git: bool,
}

fn has(names: &[CString], wanted: &CStr) -> bool {
    names.iter().any(|name| name.as_c_str() == wanted)
}

fn has_one_of(names: &[CString], wanted: &[&CStr]) -> bool {
    wanted.iter().any(|name| has(names, name))
}

impl Beside {
    #[must_use]
    pub(super) fn of(names: &[CString]) -> Beside {
        Beside {
            lists: Lists {
                rust: has(names, c"Cargo.toml"),
                node: has(names, c"package.json") && has_one_of(names, &NODE_LOCKS),
                python: has_one_of(names, &PYTHON_LOCKS),
            },
            containers: has_one_of(names, &CONTAINER_FILES),
            git: has(names, c".git"),
        }
    }

    #[must_use]
    pub(super) fn makes(self, name: &CStr) -> Option<BuildKind> {
        match name.to_bytes() {
            b"target" if self.lists.rust => Some(BuildKind::Rust),
            b"node_modules" if self.lists.node => Some(BuildKind::Node),
            b".venv" | b"venv" if self.lists.python => Some(BuildKind::Python),
            _ => None,
        }
    }
}

#[must_use]
pub(super) fn is_really_a_build(
    looks_like: Option<BuildKind>,
    name: &str,
    folder: BorrowedFd<'_>,
    names: &[CString],
) -> bool {
    let has_the_tag =
        || has(names, TAG_FILE) && !has(names, SAVED_MEASUREMENTS) && holds_the_tag(folder);
    match looks_like {
        Some(BuildKind::Python) => has(names, c"pyvenv.cfg") && !has(names, SAVED_BY_APPS),
        Some(BuildKind::Node) => true,
        Some(BuildKind::Rust) => has_the_tag(),
        None => has_the_tag() && is_made_by_a_tool(name, names),
    }
}

fn is_made_by_a_tool(name: &str, names: &[CString]) -> bool {
    CACHES_OF_TOOLS.contains(&name) || has(names, LEFT_BY_CARGO)
}

fn holds_the_tag(folder: BorrowedFd<'_>) -> bool {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let Ok(file) = rustix::fs::openat(folder, TAG_FILE, flags, Mode::empty()) else {
        return false;
    };
    let mut start = [0; TAG.len()];
    std::fs::File::from(file).read_exact(&mut start).is_ok() && start == TAG
}

#[derive(Debug, Default)]
pub(super) struct Contents {
    changed: AtomicI64,
    read: AtomicI64,
    searched: AtomicI64,
    may_hold_work: AtomicBool,
}

impl Contents {
    pub(super) fn touched(&self, at: i64) {
        self.changed.fetch_max(at, Ordering::Relaxed);
    }

    pub(super) fn was_read(&self, name: &CStr, at: i64) {
        let is_for_people_or_compilers = NEVER_READ_TO_RUN
            .iter()
            .any(|end| name.to_bytes().ends_with(end));
        if is_for_people_or_compilers {
            self.searched.fetch_max(at, Ordering::Relaxed);
        } else if name != TAG_FILE {
            self.read.fetch_max(at, Ordering::Relaxed);
        }
    }

    fn may_have_been_run_lately(&self, now: i64) -> bool {
        let read = self.read.load(Ordering::Relaxed);
        let searched = self.searched.load(Ordering::Relaxed);
        let was_read_by_more_than_a_search = read > searched + A_SEARCH_TAKES;
        let a_search_hides_it = now - searched < A_WEEKLY_PROGRAM_RAN_AGAIN;
        now - read <= UNTOUCHED_SECONDS && (was_read_by_more_than_a_search || a_search_hides_it)
    }

    pub(super) fn may_hold_work(&self) {
        self.may_hold_work.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub(super) fn are_only_old_output(&self, now: i64) -> bool {
        !self.may_hold_work.load(Ordering::Relaxed)
            && !self.may_have_been_run_lately(now)
            && now - self.changed.load(Ordering::Relaxed) > UNTOUCHED_SECONDS
    }
}

#[derive(Debug)]
pub(super) struct Build {
    pub(super) folder: Arc<Trail>,
    pub(super) project: Arc<Project>,
    pub(super) contents: Arc<Contents>,
    pub(super) slot: Arc<Slot>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60;

    #[test]
    fn a_program_that_was_run_keeps_its_build_and_a_search_does_not() {
        let old_after = |reads: &[(&CStr, i64)]| {
            let contents = Contents::default();
            for (name, days_ago) in reads {
                contents.was_read(name, (1000 - days_ago) * DAY);
            }
            contents.are_only_old_output(1000 * DAY)
        };
        assert!(old_after(&[(c"app", 31), (c"notes.md", 31)]));
        assert!(!old_after(&[(c"app", 26)]));
        assert!(old_after(&[(c"app", 9), (c"notes.md", 9)]));
        assert!(!old_after(&[(c"app", 3), (c"notes.md", 20)]));
        assert!(!old_after(&[(c"app", 7), (c"notes.md", 7)]));
        assert!(old_after(&[(TAG_FILE, 0)]));
    }
}
