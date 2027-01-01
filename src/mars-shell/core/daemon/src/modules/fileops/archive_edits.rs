use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rustix::fs::FileType;
use serde_json::Value;

use super::super::files::archive::names::overlap;
use super::super::files::archive::path::{Inside, joined, parent_of, split};
use super::super::files::commands::absolute;
use super::super::files::mime::MimeDb;
use super::super::files::naming;
use super::commands;
use super::job::{JobKind, Request};
use super::lane::Lane;
use super::mounts;
use super::plan;
use crate::args;
use crate::mailbox::CmdError;
use crate::util::wire_path;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Edit {
    Add {
        #[serde(with = "wire_path::many")]
        sources: Vec<PathBuf>,
        into: String,
        moving: bool,
    },
    Remove(Vec<String>),
    Rename {
        from: String,
        to: String,
    },
    NewFolder(String),
}

impl Edit {
    fn touched(&self) -> Vec<String> {
        match self {
            Edit::Add { sources, into, .. } => sources
                .iter()
                .filter_map(|source| source.file_name()?.to_str())
                .map(|name| joined(into, name))
                .collect(),
            Edit::Remove(names) => names.clone(),
            Edit::Rename { from, to } => vec![from.clone(), to.clone()],
            Edit::NewFolder(path) => vec![path.clone()],
        }
    }
}

#[must_use]
pub(super) fn joins(queued: &Request, request: &Request) -> bool {
    queued.kind == JobKind::ArchiveEdit
        && request.kind == JobKind::ArchiveEdit
        && queued.into == request.into
        && queued.on_clash == request.on_clash
        && queued.window == request.window
        && !queued.retrying
        && !request.retrying
        && !conflict(&queued.edits, &request.edits)
}

#[must_use]
fn conflict(ours: &[Edit], theirs: &[Edit]) -> bool {
    let theirs: Vec<String> = theirs.iter().flat_map(Edit::touched).collect();
    ours.iter()
        .flat_map(Edit::touched)
        .any(|inner| theirs.iter().any(|other| overlap(&inner, other)))
}

fn read_only(path: &Path) -> CmdError {
    CmdError::new(
        "read_only",
        format!(
            "{} is inside an archive, which can't be changed",
            path.display()
        ),
    )
}

fn inside(path: &Path, mime: &MimeDb) -> Option<Inside> {
    let folder = rustix::fs::lstat(path)
        .is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::Directory);
    if folder {
        return None;
    }
    split(path, mime)
}

fn entry_in_archive(path: &Path, mime: &MimeDb) -> Option<Inside> {
    inside(path, mime).filter(|entry| !entry.inner.is_empty())
}

fn edit_request(archive: PathBuf, sources: Vec<PathBuf>, edit: Edit, args: &Value) -> Request {
    Request {
        kind: JobKind::ArchiveEdit,
        sources,
        into: Some(archive),
        window: commands::window(args).ok().flatten(),
        on_clash: commands::on_clash(args).ok().flatten(),
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits: vec![edit],
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    }
}

pub(super) fn routed(request: &mut Request) -> Result<(), CmdError> {
    let mime = MimeDb::installed();
    match request.kind {
        JobKind::Copy | JobKind::Move => {
            let Some(target) = request.into.as_deref().and_then(|into| inside(into, &mime)) else {
                return Ok(());
            };
            if let Some(packed) = request
                .sources
                .iter()
                .find(|source| entry_in_archive(source, &mime).is_some())
            {
                return Err(CmdError::new(
                    "read_only",
                    format!(
                        "{} is in an archive; items go from one archive into another only through a folder",
                        packed.display()
                    ),
                ));
            }
            request.edits = vec![Edit::Add {
                sources: request.sources.clone(),
                into: target.inner,
                moving: request.kind == JobKind::Move,
            }];
            request.kind = JobKind::ArchiveEdit;
            request.into = Some(target.archive);
            Ok(())
        }
        JobKind::Trash | JobKind::Delete => {
            let mut found: Option<(PathBuf, Vec<String>)> = None;
            for source in &request.sources {
                let Some(entry) = entry_in_archive(source, &mime) else {
                    continue;
                };
                match &mut found {
                    None => found = Some((entry.archive, vec![entry.inner])),
                    Some((archive, names)) if *archive == entry.archive => names.push(entry.inner),
                    Some(_) => return Err(read_only(source)),
                }
            }
            let Some((archive, names)) = found else {
                return Ok(());
            };
            if names.len() != request.sources.len() {
                return Err(read_only(&archive));
            }
            request.kind = JobKind::ArchiveEdit;
            request.sources = Vec::new();
            request.into = Some(archive);
            request.edits = vec![Edit::Remove(names)];
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn rename_request(args: &Value) -> Result<Request, CmdError> {
    let path = absolute(args, "path")?;
    let name = args::text(args, "name")?;
    if let Some(problem) = naming::problem(OsStr::new(name)) {
        return Err(CmdError::bad_request(format!("name: {}", problem.as_str())));
    }
    let entry = entry_in_archive(&path, &MimeDb::installed()).ok_or_else(|| read_only(&path))?;
    let to = joined(parent_of(&entry.inner), name);
    let edit = Edit::Rename {
        from: entry.inner,
        to,
    };
    Ok(edit_request(entry.archive, Vec::new(), edit, args))
}

#[must_use]
pub(super) fn new_folder_request(args: &Value) -> Option<Request> {
    let folder = absolute(args, "folder").ok()?;
    let entry = inside(&folder, &MimeDb::installed())?;
    let edit = Edit::NewFolder(joined(&entry.inner, naming::NEW_FOLDER));
    Some(edit_request(entry.archive, Vec::new(), edit, args))
}

#[must_use]
pub(super) fn new_folder_path(request: &Request) -> Option<PathBuf> {
    match request.edits.as_slice() {
        [Edit::NewFolder(inner)] => Some(request.into.as_ref()?.join(inner)),
        _ => None,
    }
}

fn not_there(path: &Path) -> CmdError {
    CmdError::not_found(format!("{} isn't there", path.display()))
}

pub(super) fn admitted(request: &Request) -> Result<Option<Lane>, CmdError> {
    let archive = request
        .into
        .as_deref()
        .ok_or_else(|| CmdError::bad_request("into: an archive".into()))?;
    let stat = rustix::fs::lstat(archive).map_err(|_| not_there(archive))?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(not_there(archive));
    }
    if mounts::stallable_top(archive).is_some() {
        let name = archive
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(CmdError::new(
            "read_only",
            format!("{name} is on a network or removable mount; copy it out to change it"),
        ));
    }
    plan::writable(archive.parent().unwrap_or(Path::new("/")))?;
    for source in &request.sources {
        if rustix::fs::lstat(source).is_err() && !request.retrying {
            return Err(not_there(source));
        }
        if archive.starts_with(source) {
            return Err(CmdError::new(
                "into_itself",
                format!("{} can't go inside itself", source.display()),
            ));
        }
    }
    Ok(Some(Lane {
        source_device: stat.st_dev,
        target_device: stat.st_dev,
        archive: Some(stat.st_ino),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remove(names: &[&str]) -> Vec<Edit> {
        vec![Edit::Remove(
            names.iter().map(ToString::to_string).collect(),
        )]
    }

    #[test]
    fn edits_on_separate_names_coalesce_and_overlapping_ones_wait() {
        let rename = vec![Edit::Rename {
            from: "docs".into(),
            to: "papers".into(),
        }];
        assert!(!conflict(&remove(&["a.txt"]), &remove(&["b.txt"])));
        assert!(!conflict(&remove(&["docsx"]), &rename));
        assert!(conflict(&remove(&["docs/a.txt"]), &rename));
        assert!(conflict(&remove(&["papers"]), &rename));
        let add = vec![Edit::Add {
            sources: vec![PathBuf::from("/home/u/a.txt")],
            into: "docs".into(),
            moving: false,
        }];
        assert!(conflict(&add, &rename));
        assert!(!conflict(&add, &remove(&["docs/b.txt"])));
    }
}
