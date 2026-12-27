use std::fs;
use std::fs::File;
use std::io;
use std::io::Read;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rustix::event::{self, PollFd, PollFlags};
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use rustix::io::Errno;
use thiserror::Error;

use super::desc::{self, DamagedDesc, Span, TextPool};
use super::launchers;

pub(super) const LOCAL_FOLDER: &str = "local";
pub(crate) const PACMAN_LOCK_FILE: &str = "db.lck";
pub(crate) const LISTS_CHANGED_FILE: &str = "lists-changed";
const DESC_FILE: &str = "desc";
const FILES_FILE: &str = "files";
const INSTALL_ROOT: &str = "/";
const DEPENDENCY_REASON: u64 = 1;
const SIGNED: &str = "pgp";
const EVENT_BUFFER_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum InstallReason {
    Explicit,
    Dependency,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct LocalPackage<'db> {
    pub(crate) name: &'db str,
    pub(crate) version: &'db str,
    pub(crate) installed_size: u64,
    pub(crate) reason: InstallReason,
    pub(crate) groups: &'db str,
    pub(crate) provides: &'db str,
    pub(crate) conflicts: &'db str,
    pub(crate) base: &'db str,
    pub(crate) signed: bool,
    pub(crate) build_date: Option<u64>,
}

struct LocalRecord {
    name: Span,
    version: Span,
    installed_size: u64,
    reason: InstallReason,
    groups: Span,
    provides: Span,
    conflicts: Span,
    base: Span,
    signed: bool,
    build_date: Option<u64>,
    launchers: OnceLock<Vec<String>>,
}

#[derive(Debug, Error)]
pub(crate) enum LocalDbError {
    #[error("reading {}: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{}: {source}", path.display())]
    Damaged { path: PathBuf, source: DamagedDesc },
}

#[derive(Default)]
pub(crate) struct LocalDb {
    folder: PathBuf,
    text: TextPool,
    records: Vec<LocalRecord>,
}

impl LocalDb {
    pub(crate) fn read(folder: &Path) -> Result<LocalDb, LocalDbError> {
        let read_failed = |source| LocalDbError::Read {
            path: folder.to_owned(),
            source,
        };
        let mut db = LocalDb {
            folder: folder.to_owned(),
            ..LocalDb::default()
        };
        let mut desc_path = folder.to_path_buf();
        let mut desc_bytes = Vec::new();
        for entry in fs::read_dir(folder).map_err(read_failed)? {
            let entry = entry.map_err(read_failed)?;
            if !entry.file_type().map_err(read_failed)?.is_dir() {
                continue;
            }
            desc_path.push(entry.file_name());
            desc_path.push(DESC_FILE);
            let added = db.add_package(&desc_path, &mut desc_bytes);
            desc_path.pop();
            desc_path.pop();
            added?;
        }
        let text = &db.text;
        db.records
            .sort_unstable_by(|left, right| text.text(left.name).cmp(text.text(right.name)));
        db.text.shrink_to_fit();
        Ok(db)
    }

    fn add_package(
        &mut self,
        desc_path: &Path,
        desc_bytes: &mut Vec<u8>,
    ) -> Result<(), LocalDbError> {
        desc_bytes.clear();
        let read = File::open(desc_path).and_then(|mut file| file.read_to_end(desc_bytes));
        match read {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(source) => {
                return Err(LocalDbError::Read {
                    path: desc_path.to_owned(),
                    source,
                });
            }
        }
        let desc = String::from_utf8_lossy(desc_bytes);
        let record =
            local_record(&desc, &mut self.text).map_err(|source| LocalDbError::Damaged {
                path: desc_path.to_owned(),
                source,
            })?;
        self.records.push(record);
        Ok(())
    }

    #[must_use]
    pub(crate) fn package(&self, name: &str) -> Option<LocalPackage<'_>> {
        self.record(name).map(|record| self.view(record))
    }

    #[must_use]
    pub(crate) fn launchers(&self, name: &str) -> &[String] {
        self.record(name).map_or(&[], |record| {
            record
                .launchers
                .get_or_init(|| self.installed_launchers(record))
        })
    }

    fn record(&self, name: &str) -> Option<&LocalRecord> {
        let index = self
            .records
            .binary_search_by(|record| self.text.text(record.name).cmp(name))
            .ok()?;
        Some(&self.records[index])
    }

    fn installed_launchers(&self, record: &LocalRecord) -> Vec<String> {
        let entry = format!(
            "{}-{}",
            self.text.text(record.name),
            self.text.text(record.version)
        );
        let files_path = self.folder.join(entry).join(FILES_FILE);
        match fs::read_to_string(&files_path) {
            Ok(files_list) => launchers::shown_launchers(&files_list, |path| {
                fs::read_to_string(Path::new(INSTALL_ROOT).join(path)).ok()
            }),
            Err(error) => {
                log::warn!("reading {}: {error}", files_path.display());
                Vec::new()
            }
        }
    }

    pub(crate) fn packages(&self) -> impl Iterator<Item = LocalPackage<'_>> {
        self.records.iter().map(|record| self.view(record))
    }

    fn view(&self, record: &LocalRecord) -> LocalPackage<'_> {
        LocalPackage {
            name: self.text.text(record.name),
            version: self.text.text(record.version),
            installed_size: record.installed_size,
            reason: record.reason,
            groups: self.text.text(record.groups),
            provides: self.text.text(record.provides),
            conflicts: self.text.text(record.conflicts),
            base: self.text.text(record.base),
            signed: record.signed,
            build_date: record.build_date,
        }
    }
}

fn local_record(desc: &str, text: &mut TextPool) -> Result<LocalRecord, DamagedDesc> {
    let mut name = None;
    let mut version = None;
    let mut installed_size = 0;
    let mut reason = InstallReason::Explicit;
    let mut groups = Span::default();
    let mut provides = Span::default();
    let mut conflicts = Span::default();
    let mut base = Span::default();
    let mut signed = false;
    let mut build_date = None;
    for section in desc::sections(desc) {
        match section.key {
            "NAME" => name = Some(text.keep(section.value)),
            "VERSION" => version = Some(text.keep(section.value)),
            "SIZE" => installed_size = section.number()?,
            "GROUPS" => groups = text.keep(section.value),
            "REASON" if section.number()? == DEPENDENCY_REASON => {
                reason = InstallReason::Dependency;
            }
            "PROVIDES" => provides = text.keep(section.value),
            "CONFLICTS" => conflicts = text.keep(section.value),
            "BASE" => base = text.keep(section.value),
            "BUILDDATE" => build_date = section.number().ok(),
            "VALIDATION" => signed = section.value.lines().any(|kind| kind == SIGNED),
            _ => {}
        }
    }
    Ok(LocalRecord {
        name: name.ok_or_else(|| desc::missing("NAME"))?,
        version: version.ok_or_else(|| desc::missing("VERSION"))?,
        installed_size,
        reason,
        groups,
        provides,
        conflicts,
        base,
        signed,
        build_date,
        launchers: OnceLock::new(),
    })
}

pub(crate) struct PackagesWatch {
    inotify: OwnedFd,
}

impl PackagesWatch {
    pub(crate) fn start(db_folder: &Path, own_lists: &Path) -> io::Result<PackagesWatch> {
        let inotify = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        inotify::add_watch(&inotify, db_folder, WatchFlags::DELETE)?;
        let watch = PackagesWatch { inotify };
        if let Err(error) = watch.add_own_lists(own_lists) {
            log::warn!("newly downloaded lists show only after the Store restarts: {error}");
        }
        Ok(watch)
    }

    fn add_own_lists(&self, own_lists: &Path) -> io::Result<()> {
        fs::create_dir_all(own_lists)?;
        inotify::add_watch(&self.inotify, own_lists, WatchFlags::CLOSE_WRITE)?;
        Ok(())
    }

    pub(crate) fn wait_for_change(&self) -> io::Result<()> {
        let mut events = [MaybeUninit::<u8>::uninit(); EVENT_BUFFER_BYTES];
        loop {
            match event::poll(&mut [PollFd::new(&self.inotify, PollFlags::IN)], None) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
            if self.packages_changed(&mut events)? {
                return Ok(());
            }
        }
    }

    fn packages_changed(&self, events: &mut [MaybeUninit<u8>]) -> io::Result<bool> {
        let mut reader = inotify::Reader::new(&self.inotify, events);
        let mut changed = false;
        loop {
            match reader.next() {
                Ok(event) => {
                    changed |= event.file_name().is_some_and(|name| {
                        [PACMAN_LOCK_FILE, LISTS_CHANGED_FILE]
                            .iter()
                            .any(|file| name.to_bytes() == file.as_bytes())
                    });
                }
                Err(Errno::AGAIN) => return Ok(changed),
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl AsFd for PackagesWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.inotify.as_fd()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::env;
    use std::process;

    use super::*;

    pub(crate) const FIREFOX_DESC: &str = "%NAME%\nfirefox\n\n%VERSION%\n145.0-1\n\n\
        %BUILDDATE%\n1794117838\n\n%PACKAGER%\nAlice <alice@example.org>\n\n\
        %SIZE%\n250000000\n\n%PROVIDES%\nwebbrowser\n\n";
    pub(crate) const FOREIGN_DESC: &str = "%NAME%\nlocalsend-bin\n\n%VERSION%\n1.17.0-1\n\n\
        %BUILDDATE%\n1794117000\n\n%PACKAGER%\nUnknown Packager\n\n%REASON%\n1\n\n%GROUPS%\nlocal-tools\n\n";

    pub(crate) fn local_db_folder(test: &str, descs: &[(&str, &str)]) -> PathBuf {
        let folder = env::temp_dir().join(format!("mars-store-local-{}-{test}", process::id()));
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        fs::create_dir_all(&folder).unwrap();
        for (entry, desc) in descs {
            fs::create_dir_all(folder.join(entry)).unwrap();
            fs::write(folder.join(entry).join(DESC_FILE), desc).unwrap();
        }
        fs::write(folder.join("ALPM_DB_VERSION"), "9\n").unwrap();
        folder
    }

    #[test]
    fn reads_packages_by_name_and_skips_half_written_entries() {
        let folder = local_db_folder(
            "read",
            &[
                ("localsend-bin-1.17.0-1", FOREIGN_DESC),
                ("firefox-145.0-1", FIREFOX_DESC),
            ],
        );
        fs::create_dir_all(folder.join("half-written-1.0-1")).unwrap();
        let db = LocalDb::read(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();

        let names: Vec<&str> = db.packages().map(|package| package.name).collect();
        assert_eq!(names, ["firefox", "localsend-bin"]);
        let firefox = db.package("firefox").unwrap();
        assert_eq!(firefox.version, "145.0-1");
        assert_eq!(firefox.installed_size, 250_000_000);
        assert_eq!(firefox.build_date, Some(1_794_117_838));
        assert_eq!(firefox.reason, InstallReason::Explicit);
        let foreign = db.package("localsend-bin").unwrap();
        assert_eq!(foreign.reason, InstallReason::Dependency);
        assert_eq!(foreign.installed_size, 0);
        assert!(db.package("chromium").is_none());
    }

    #[test]
    fn a_desc_without_a_version_is_reported_with_its_path() {
        let folder = local_db_folder("damaged", &[("broken-1-1", "%NAME%\nbroken\n\n")]);
        let error = LocalDb::read(&folder).err().unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let message = error.to_string();
        assert!(message.contains("broken-1-1/desc"), "{message}");
        assert!(message.contains("%VERSION%"), "{message}");
    }
}
