use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::mime::{Kind, MimeDb};
use super::super::naming;
use crate::util::fingerprint::Fingerprint;
use crate::util::helper_child::Request;
use crate::util::wire_path::{path_from_wire, wire_path};

const SINGLE_STREAMS: &[&str] = &[
    "application/gzip",
    "application/x-bzip2",
    "application/x-xz",
    "application/zstd",
    "application/x-lzma",
    "application/x-compress",
    "application/x-lz4",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Inside {
    pub archive: PathBuf,
    pub inner: String,
}

#[must_use]
pub fn is_browsable(mime: &MimeDb, name: &str) -> bool {
    is_browsable_type(mime, mime.by_name(name))
}

#[must_use]
pub(crate) fn is_browsable_type(mime: &MimeDb, found: &str) -> bool {
    mime.kind(found) == Kind::Archive && !SINGLE_STREAMS.contains(&mime.canonical(found))
}

#[must_use]
pub(crate) fn is_single_stream(mime: &MimeDb, name: &str) -> bool {
    SINGLE_STREAMS.contains(&mime.canonical(mime.by_name(name)))
}

#[must_use]
pub(crate) fn unpacked_name(mime: &MimeDb, archive_name: &str) -> Option<String> {
    if !is_single_stream(mime, archive_name) {
        return None;
    }
    let stem = naming::stem(archive_name);
    let own = naming::problem(OsStr::new(stem)).is_none();
    Some(if own { stem } else { archive_name }.to_string())
}

#[must_use]
pub(crate) fn split_for_extract(path: &Path, mime: &MimeDb) -> Option<Inside> {
    split(path, mime).or_else(|| single_stream(path, mime))
}

#[must_use]
pub fn is_stream_file(path: &Path, mime: &MimeDb) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| is_single_stream(mime, name))
        && path.symlink_metadata().is_ok_and(|found| found.is_file())
}

fn single_stream(path: &Path, mime: &MimeDb) -> Option<Inside> {
    is_stream_file(path, mime).then(|| Inside {
        archive: path.to_path_buf(),
        inner: String::new(),
    })
}

#[must_use]
pub(crate) fn split(path: &Path, mime: &MimeDb) -> Option<Inside> {
    let mut archive = PathBuf::from("/");
    let mut parts = path.strip_prefix("/").ok()?.components();
    for part in parts.by_ref() {
        archive.push(part);
        let stat = rustix::fs::lstat(&archive).ok()?;
        if rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Directory {
            continue;
        }
        let name = part.as_os_str().to_str()?;
        if !rustix::fs::FileType::from_raw_mode(stat.st_mode).is_file() || !is_browsable(mime, name)
        {
            return None;
        }
        let inner = parts.as_path().to_str()?.trim_end_matches('/');
        if !inner.is_empty() && !inner.split('/').all(is_plain_part) {
            return None;
        }
        return Some(Inside {
            archive,
            inner: inner.to_string(),
        });
    }
    None
}

fn is_plain_part(part: &str) -> bool {
    !matches!(part, "" | "." | "..")
}

#[must_use]
pub(crate) fn parent_and_name(inner: &str) -> (&str, &str) {
    inner.rsplit_once('/').unwrap_or(("", inner))
}

#[must_use]
pub(crate) fn parent_of(inner: &str) -> &str {
    parent_and_name(inner).0
}

#[must_use]
pub(crate) fn name_of(inner: &str) -> &str {
    parent_and_name(inner).1
}

#[must_use]
pub(crate) fn joined(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

pub(crate) fn split_in_child(request: Request) {
    let Some(paths) = request.args["paths"].as_array() else {
        return request.fail("bad_request", "paths: a list of paths");
    };
    let mime = MimeDb::load();
    let found: Vec<Value> = paths
        .iter()
        .map(|path| {
            let inside = path_from_wire(path).and_then(|path| split_for_extract(&path, &mime))?;
            let identity = Fingerprint::read_through_links(&inside.archive).ok();
            Some(json!({
                "archive": wire_path(&inside.archive),
                "inner": inside.inner,
                "identity": identity,
            }))
        })
        .map(|found| found.unwrap_or(Value::Null))
        .collect();
    request.done(json!({ "found": found }));
}

#[must_use]
pub(crate) fn split_from_wire(wire: &Value) -> Option<(Inside, Option<Fingerprint>)> {
    let inside = Inside {
        archive: path_from_wire(&wire["archive"])?,
        inner: wire["inner"].as_str()?.to_string(),
    };
    Some((
        inside,
        serde_json::from_value(wire["identity"].clone()).ok(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system_types() -> MimeDb {
        MimeDb::from_folders(vec![PathBuf::from("/usr/share/mime")])
    }

    #[test]
    fn the_archive_is_the_first_regular_file_on_the_path() {
        let folder = tempfile_folder("split");
        std::fs::write(folder.join("a.zip"), b"PK").unwrap();
        std::fs::write(folder.join("notes.txt"), b"x").unwrap();
        std::fs::write(folder.join("one.gz"), b"x").unwrap();
        let mime = system_types();
        assert_eq!(
            split(&folder.join("a.zip/dir/x.txt"), &mime),
            Some(Inside {
                archive: folder.join("a.zip"),
                inner: "dir/x.txt".into()
            })
        );
        assert_eq!(
            split(&folder.join("a.zip"), &mime).map(|inside| inside.inner),
            Some(String::new())
        );
        assert_eq!(split(&folder.join("notes.txt/x"), &mime), None);
        assert_eq!(split(&folder.join("one.gz/x"), &mime), None);
        assert_eq!(split(&folder, &mime), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn inner_paths_that_climb_or_have_empty_parts_are_not_inside() {
        let folder = tempfile_folder("climb");
        std::fs::write(folder.join("a.zip"), b"PK").unwrap();
        let mime = system_types();
        for inner in ["..", "../x", "d/../../x", "d/./x", "d//x", "d/.."] {
            let path = PathBuf::from(format!("{}/a.zip/{inner}", folder.display()));
            assert_eq!(split(&path, &mime), None, "{inner}");
        }
        assert_eq!(
            split(&folder.join("a.zip/d/x/"), &mime).map(|inside| inside.inner),
            Some("d/x".into())
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_single_compressed_file_is_a_stream_beside_its_unpacked_name() {
        let folder = tempfile_folder("stream");
        let mime = system_types();
        for (name, output) in [
            ("notes.txt.gz", "notes.txt"),
            ("dump.sql.zst", "dump.sql"),
            ("a.b.bz2", "a.b"),
            ("x.xz", "x"),
            ("y.lzma", "y"),
            ("z.lz4", "z"),
            ("old.Z", "old"),
        ] {
            assert!(is_single_stream(&mime, name), "{name}");
            assert_eq!(
                unpacked_name(&mime, name).as_deref(),
                Some(output),
                "{name}"
            );
            std::fs::write(folder.join(name), b"x").unwrap();
            assert_eq!(
                split_for_extract(&folder.join(name), &mime),
                Some(Inside {
                    archive: folder.join(name),
                    inner: String::new()
                }),
                "{name}"
            );
            assert_eq!(split(&folder.join(name), &mime), None, "{name}");
            assert!(!is_browsable(&mime, name), "{name}");
        }
        for name in ["a.tar.gz", "a.zip", "a.txt", "a.tgz", "a.tar.zst"] {
            assert!(!is_single_stream(&mime, name), "{name}");
            assert_eq!(unpacked_name(&mime, name), None, "{name}");
        }
        std::fs::create_dir(folder.join("dir.gz")).unwrap();
        assert_eq!(split_for_extract(&folder.join("dir.gz"), &mime), None);
        assert_eq!(split_for_extract(&folder.join("none.gz"), &mime), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn tempfile_folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("mars-archive-path-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }
}
