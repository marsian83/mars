use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::archive;
use super::folders::PlaceFacts;
use super::listing::{Facts, MOST_ROWS};
use super::mime::MimeDb;
use crate::modules::helper_ops;
use crate::util::helper::{HelperError, HelperPool, Reply};
use crate::util::helper_child::Request;
use crate::util::wire_path::{self, StoredPath};

const STAYS_IDLE: Duration = Duration::from_secs(15);
const QUIET_LIMIT: Duration = Duration::from_secs(2);
const BATCH: usize = 500;

pub(super) struct Read {
    pub entries: io::Result<Vec<(OsString, Facts)>>,
    pub truncated: bool,
    pub facts: PlaceFacts,
    pub inside: Option<archive::Inside>,
}

#[derive(Clone)]
pub(super) struct FolderHelpers(HelperPool<PathBuf>);

impl Default for FolderHelpers {
    fn default() -> FolderHelpers {
        FolderHelpers(HelperPool::new(helper_ops::program(), STAYS_IDLE))
    }
}

impl FolderHelpers {
    pub(super) async fn read_folder(&self, top: &Path, path: &Path) -> Read {
        let args = json!({"path": wire_path::wire_path(path)});
        let mut read = Read {
            entries: Ok(Vec::new()),
            truncated: false,
            facts: PlaceFacts::default(),
            inside: None,
        };
        let mut call = match self.0.call(&top.to_path_buf(), "files.read_folder", args) {
            Ok(call) => call,
            Err(error) => return failed(read, &error),
        };
        let mut found = Vec::new();
        loop {
            match call.next_within(QUIET_LIMIT).await {
                Ok(Reply::Note(batch)) => found.extend(named_facts(&batch)),
                Ok(Reply::Done(done)) => {
                    read.facts = PlaceFacts::from_wire(&done["facts"]);
                    read.truncated = done["truncated"].as_bool().unwrap_or(false);
                    read.inside = inside_from_wire(&done["inside"]);
                    read.entries = match done["error"].as_i64() {
                        Some(errno) => Err(os_error(errno)),
                        None => Ok(found),
                    };
                    return read;
                }
                Ok(Reply::Failed(failure)) => {
                    return failed(read, &HelperError::Failed(failure));
                }
                Ok(Reply::Gone) => return failed(read, &HelperError::Gone),
                Err(error) => return failed(read, &error),
            }
        }
    }

    pub(super) async fn read_names(
        &self,
        top: &Path,
        path: &Path,
        names: &[OsString],
    ) -> (Vec<(OsString, Option<Facts>)>, PlaceFacts) {
        let wire_names: Vec<StoredPath> = names
            .iter()
            .map(|name| StoredPath::from(name.as_ref()))
            .collect();
        let args = json!({"path": wire_path::wire_path(path), "names": wire_names});
        let answered = match self.0.call(&top.to_path_buf(), "files.read_names", args) {
            Ok(call) => call.answer_within(QUIET_LIMIT).await,
            Err(error) => Err(error),
        };
        let Ok(done) = answered else {
            let unknown = names.iter().map(|name| (name.clone(), None)).collect();
            return (unknown, PlaceFacts::default());
        };
        let found = named_facts(&done);
        let entries = names
            .iter()
            .map(|name| {
                let facts = found
                    .iter()
                    .find(|(found, _)| found == name)
                    .map(|(_, facts)| *facts);
                (name.clone(), facts)
            })
            .collect();
        (entries, PlaceFacts::from_wire(&done["facts"]))
    }
}

fn inside_from_wire(wire: &Value) -> Option<archive::Inside> {
    Some(archive::Inside {
        archive: wire_path::path_from_wire(&wire["archive"])?,
        inner: wire["inner"].as_str()?.to_string(),
    })
}

fn failed(mut read: Read, error: &HelperError) -> Read {
    let kind = match error {
        HelperError::TimedOut => io::ErrorKind::TimedOut,
        HelperError::Spawn(_) | HelperError::Gone | HelperError::Failed(_) => io::ErrorKind::Other,
    };
    read.entries = Err(io::Error::new(kind, error.to_string()));
    read
}

fn os_error(errno: i64) -> io::Error {
    i32::try_from(errno).map_or_else(
        |_| io::ErrorKind::Other.into(),
        io::Error::from_raw_os_error,
    )
}

fn named_facts(value: &Value) -> Vec<(OsString, Facts)> {
    let named: Vec<(StoredPath, Facts)> =
        serde_json::from_value(value["entries"].clone()).unwrap_or_default();
    named
        .into_iter()
        .map(|(name, facts)| (PathBuf::from(name).into_os_string(), facts))
        .collect()
}

fn wire_entry(name: &OsString, facts: Facts) -> (StoredPath, Facts) {
    (StoredPath::from(name.as_ref()), facts)
}

fn errno_of(error: &io::Error) -> i32 {
    error
        .raw_os_error()
        .unwrap_or_else(|| rustix::io::Errno::IO.raw_os_error())
}

pub(crate) fn read_folder(request: Request) {
    let Some(path) = wire_path::path_from_wire(&request.args["path"]) else {
        return request.fail("bad_request", "path: a path");
    };
    let facts = PlaceFacts::of(&path).to_wire();
    let found = match fs::read_dir(&path) {
        Ok(found) => found,
        Err(error) => {
            let inside = (error.kind() == io::ErrorKind::NotADirectory)
                .then(|| archive::path::split(&path, &MimeDb::load()))
                .flatten()
                .map(|inside| json!({"archive": wire_path::wire_path(&inside.archive), "inner": inside.inner}));
            return request
                .done(json!({"facts": facts, "error": errno_of(&error), "inside": inside}));
        }
    };
    let mut batch = Vec::new();
    let mut listed = 0;
    let mut truncated = false;
    for entry in found.flatten() {
        let name = entry.file_name();
        if listed == MOST_ROWS {
            truncated = true;
            break;
        }
        if let Ok(facts) = Facts::read(&path.join(&name)) {
            batch.push(wire_entry(&name, facts));
            listed += 1;
        }
        if batch.len() == BATCH {
            request.note(json!({"entries": std::mem::take(&mut batch)}));
        }
    }
    request.note(json!({"entries": batch}));
    request.done(json!({"facts": facts, "truncated": truncated}));
}

pub(crate) fn read_names(request: Request) {
    let Some(path) = wire_path::path_from_wire(&request.args["path"]) else {
        return request.fail("bad_request", "path: a path");
    };
    let names: Vec<StoredPath> =
        serde_json::from_value(request.args["names"].clone()).unwrap_or_default();
    let entries: Vec<(StoredPath, Facts)> = names
        .into_iter()
        .filter_map(|name| {
            let facts = Facts::read(&path.join(PathBuf::from(name.clone()))).ok()?;
            Some((name, facts))
        })
        .collect();
    let facts = PlaceFacts::of(&path).to_wire();
    request.done(json!({"entries": entries, "facts": facts}));
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::time::Instant;

    use super::super::super::fileops::mounts;
    use super::*;
    use mars_core_testkit::DeadMount;

    #[tokio::test]
    async fn a_folder_on_a_dead_mount_answers_an_error_within_the_limit() {
        let folder = std::env::temp_dir().join(format!("mars-files-dead-{}", std::process::id()));
        let Ok(mount) = DeadMount::new(&folder) else {
            eprintln!("no FUSE here, skipped");
            return;
        };
        let top = mounts::stallable_top(&mount.path).unwrap();
        let helpers = FolderHelpers::default();
        let started = Instant::now();
        let read = helpers.read_folder(&top, &mount.path.join("inside")).await;
        assert_eq!(read.entries.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < QUIET_LIMIT + Duration::from_secs(1));
        drop(mount);
        fs::remove_dir(&folder).ok();
    }

    #[tokio::test]
    async fn a_folder_read_by_a_helper_lists_what_a_local_read_lists() {
        let folder = std::env::temp_dir().join(format!("mars-files-helped-{}", std::process::id()));
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(folder.join("a.txt"), "hi").unwrap();
        std::os::unix::fs::symlink("nowhere", folder.join("broken")).unwrap();
        let latin1 = OsStr::from_bytes(b"caf\xe9.txt");
        fs::write(folder.join(latin1), "bytes").unwrap();
        let read = FolderHelpers::default().read_folder(&folder, &folder).await;
        let mut found = read.entries.unwrap();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let local: Vec<(OsString, Facts)> = found
            .iter()
            .map(|(name, _)| (name.clone(), Facts::read(&folder.join(name)).unwrap()))
            .collect();
        assert_eq!(found, local);
        assert_eq!(found.len(), 4);
        assert!(found.iter().any(|(name, _)| name == latin1));
        let (named, _) = FolderHelpers::default()
            .read_names(&folder, &folder, &[latin1.to_os_string()])
            .await;
        assert!(named[0].1.is_some(), "{named:?}");
        fs::remove_dir_all(&folder).ok();
    }
}
