use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use super::bookmarks;
use super::moving::{self, MoveError};
use super::naming;
use crate::args;
use crate::mailbox::CmdError;
use crate::modules::drives;
use crate::util::wire_path::{path_from_text, wire_path};
use crate::util::xdg;

const MOST_FOLDER_SUGGESTIONS: usize = 6;
const MOST_FREE_NAME_TRIES: usize = 100;

fn failed(doing: &str, path: &Path, error: &dyn std::fmt::Display) -> CmdError {
    CmdError::new(
        "failed",
        format!("Couldn't {doing} {}: {error}", path.display()),
    )
}

pub(crate) fn absolute(args: &Value, key: &str) -> Result<PathBuf, CmdError> {
    let path = path_from_text(args::text(args, key)?);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(CmdError::bad_request(format!("{key}: an absolute path")))
    }
}

fn entry_itself(path: &Path) -> Option<PathBuf> {
    let entry: PathBuf = path.components().collect();
    matches!(entry.components().next_back(), Some(Component::Normal(_))).then_some(entry)
}

fn entry(args: &Value, key: &str) -> Result<PathBuf, CmdError> {
    entry_itself(&absolute(args, key)?)
        .ok_or_else(|| CmdError::bad_request(format!("{key}: a path that names an entry")))
}

pub(crate) fn entries(args: &Value, key: &str) -> Result<Vec<PathBuf>, CmdError> {
    absolute_list(args, key)?
        .iter()
        .map(|path| {
            entry_itself(path)
                .ok_or_else(|| CmdError::bad_request(format!("{key}: paths that name entries")))
        })
        .collect()
}

fn absolute_list(args: &Value, key: &str) -> Result<Vec<PathBuf>, CmdError> {
    let paths: Vec<PathBuf> = args
        .get(key)
        .and_then(Value::as_array)
        .map(|paths| {
            paths
                .iter()
                .filter_map(Value::as_str)
                .map(path_from_text)
                .collect()
        })
        .unwrap_or_default();
    if paths.is_empty() || paths.iter().any(|path| !path.is_absolute()) {
        return Err(CmdError::bad_request(format!("{key}: absolute paths")));
    }
    Ok(paths)
}

pub(super) fn check_name(args: &Value) -> Result<Value, CmdError> {
    let folder = absolute(args, "folder")?;
    let name = args::text(args, "name")?;
    let original = args::optional_text(args, "original")?;
    Ok(naming::name_check(&folder, name, original))
}

enum Lookup {
    Found(PathBuf),
    Missing,
    Ambiguous,
}

enum OnDisk {
    Path(PathBuf),
    Ambiguous { folder: PathBuf, rest: PathBuf },
}

fn typed_from(under: Option<PathBuf>, text: &str) -> Option<(PathBuf, PathBuf)> {
    if let Some(under) = under {
        return Some((under, PathBuf::from(text)));
    }
    let in_home = text
        .strip_prefix('~')
        .filter(|rest| rest.is_empty() || rest.starts_with('/'));
    match in_home {
        Some(rest) => Some((xdg::home(), PathBuf::from(rest.trim_start_matches('/')))),
        None if text.starts_with('/') => Some((PathBuf::new(), PathBuf::from(text))),
        None => None,
    }
}

fn as_on_disk(start: PathBuf, typed: &Path) -> OnDisk {
    let mut found = start;
    let mut parts = typed.components();
    while let Some(part) = parts.next() {
        let lookup = match part {
            Component::CurDir => continue,
            Component::ParentDir => {
                found.pop();
                continue;
            }
            _ => entry_named(&found, part.as_os_str()),
        };
        match lookup {
            Lookup::Found(path) => found = path,
            Lookup::Missing => found.push(part),
            Lookup::Ambiguous => {
                let rest = Path::new(part.as_os_str()).join(parts.as_path());
                return OnDisk::Ambiguous {
                    folder: found,
                    rest,
                };
            }
        }
    }
    OnDisk::Path(found)
}

fn entry_named(folder: &Path, part: &OsStr) -> Lookup {
    let literal = folder.join(part);
    match part.to_str() {
        Some(shown) if shown.contains(char::REPLACEMENT_CHARACTER) => {
            only_entry(folder, |name| name == shown)
        }
        _ if literal.symlink_metadata().is_ok() => Lookup::Found(literal),
        _ => Lookup::Missing,
    }
}

fn only_entry(folder: &Path, shown: impl Fn(&str) -> bool) -> Lookup {
    let Ok(entries) = fs::read_dir(folder) else {
        return Lookup::Missing;
    };
    let mut matching = entries
        .flatten()
        .filter(|entry| shown(&entry.file_name().to_string_lossy()));
    match (matching.next(), matching.next()) {
        (Some(only), None) => Lookup::Found(only.path()),
        (None, _) => Lookup::Missing,
        (Some(_), Some(_)) => Lookup::Ambiguous,
    }
}

pub(super) fn resolve(args: &Value) -> Result<Value, CmdError> {
    let text = args::text(args, "text")?;
    let under = match args::optional_text(args, "under")? {
        Some(_) => Some(absolute(args, "under")?),
        None => None,
    };
    let Some((start, typed)) = typed_from(under, text) else {
        let address = drives::is_share_address(text).then(|| text.trim());
        return Ok(json!({
            "folder": null, "rest": text, "target": null, "target_is_folder": false, "folders": [],
            "address": address,
        }));
    };
    let (folder, rest, target) = match as_on_disk(start, &typed) {
        OnDisk::Path(asked) => {
            let folder = deepest_folder(&asked, text.is_empty() || text.ends_with('/'));
            let rest = asked
                .strip_prefix(&folder)
                .map(|rest| rest.to_string_lossy().into_owned())
                .unwrap_or_default();
            let target = exact_match(&folder, &rest, &asked);
            (folder, rest, target)
        }
        OnDisk::Ambiguous { folder, rest } => (folder, rest.to_string_lossy().into_owned(), None),
    };
    let mut folders = folders_starting_with(&folder, &rest);
    folders.truncate(MOST_FOLDER_SUGGESTIONS);
    Ok(json!({
        "folder": wire_path(&folder),
        "rest": rest,
        "target": target.as_deref().map(wire_path),
        "target_is_folder": target.as_deref().is_some_and(Path::is_dir),
        "folders": folders,
    }))
}

fn deepest_folder(asked: &Path, is_folder: bool) -> PathBuf {
    let mut folder = if is_folder {
        asked.to_path_buf()
    } else {
        asked.parent().unwrap_or(asked).to_path_buf()
    };
    while !folder.is_dir() {
        let Some(parent) = folder.parent() else { break };
        folder = parent.to_path_buf();
    }
    folder
}

fn exact_match(folder: &Path, rest: &str, asked: &Path) -> Option<PathBuf> {
    if asked.symlink_metadata().is_ok() {
        return Some(asked.to_path_buf());
    }
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    let rest = rest.to_lowercase();
    let Lookup::Found(only) = only_entry(folder, |name| name.to_lowercase() == rest) else {
        return None;
    };
    Some(only)
}

fn folders_starting_with(folder: &Path, rest: &str) -> Vec<Value> {
    if rest.contains('/') {
        return Vec::new();
    }
    let start = rest.to_lowercase();
    let Ok(found) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut named: Vec<(String, PathBuf)> = found
        .flatten()
        .filter(|found| found.path().is_dir())
        .map(|found| {
            (
                found.file_name().to_string_lossy().into_owned(),
                found.path(),
            )
        })
        .filter(|(name, _)| {
            name.to_lowercase().starts_with(&start)
                && (!name.starts_with('.') || rest.starts_with('.'))
        })
        .collect();
    named.sort_by(|(a, _), (b, _)| naming::natural_order(a, b));
    named
        .into_iter()
        .map(|(name, path)| json!({"path": wire_path(&path), "name": name}))
        .collect()
}

pub(super) fn rename(args: &Value) -> Result<Value, CmdError> {
    let path = entry(args, "path")?;
    let name = args::text(args, "name")?;
    if let Some(problem) = naming::problem(OsStr::new(name)) {
        return Err(CmdError::bad_request(format!("name: {}", problem.as_str())));
    }
    let renamed = path.with_file_name(name);
    match renamed_in_place(&path, &renamed) {
        Ok(()) => Ok(json!({"path": wire_path(&renamed)})),
        Err(RenameError::Move(MoveError::Taken)) => {
            Err(CmdError::new("exists", format!("{name} is already here")))
        }
        Err(RenameError::Move(MoveError::NoReplaceUnsupported)) => Err(CmdError::new(
            "failed",
            "This place can't rename without risking another file".into(),
        )),
        Err(error) => Err(failed("rename", &path, &error)),
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum RenameError {
    #[error(transparent)]
    Move(#[from] MoveError),
    #[error("it was left hidden as {}", .0.display())]
    LeftHidden(PathBuf),
}

fn renamed_in_place(path: &Path, renamed: &Path) -> Result<(), RenameError> {
    if path == renamed {
        return Ok(path
            .symlink_metadata()
            .map(drop)
            .map_err(MoveError::Failed)?);
    }
    match moving::moved_without_replacing(path, renamed) {
        Err(MoveError::Taken) if is_the_same_entry(path, renamed) => {
            renamed_through_a_free_name(path, renamed)
        }
        moved => Ok(moved?),
    }
}

#[must_use]
fn is_the_same_entry(path: &Path, other: &Path) -> bool {
    match (path.symlink_metadata(), other.symlink_metadata()) {
        (Ok(one), Ok(two)) => one.dev() == two.dev() && one.ino() == two.ino(),
        _ => false,
    }
}

fn renamed_through_a_free_name(path: &Path, renamed: &Path) -> Result<(), RenameError> {
    let free = moved_to_a_free_name(path)?;
    match moving::moved_without_replacing(&free, renamed) {
        Ok(()) => Ok(()),
        Err(error) => {
            put_back(&free, path)?;
            Err(error.into())
        }
    }
}

pub(super) fn put_back(hidden: &Path, path: &Path) -> Result<(), RenameError> {
    moving::moved_without_replacing(hidden, path)
        .map_err(|_| RenameError::LeftHidden(hidden.to_path_buf()))
}

fn moved_to_a_free_name(path: &Path) -> Result<PathBuf, MoveError> {
    for attempt in 0..MOST_FREE_NAME_TRIES {
        let free = path.with_file_name(format!(".mars-rename-{attempt}"));
        match moving::moved_without_replacing(path, &free) {
            Err(MoveError::Taken) => {}
            moved => return moved.map(|()| free),
        }
    }
    Err(MoveError::Taken)
}

pub(super) fn pin(args: &Value) -> Result<Value, CmdError> {
    let path = absolute(args, "path")?;
    let label = args::optional_text(args, "label")?;
    bookmarks::pin(&path, label).map_err(|error| failed("pin", &path, &error))?;
    Ok(json!({}))
}

pub(super) fn unpin(args: &Value) -> Result<Value, CmdError> {
    let path = absolute(args, "path")?;
    bookmarks::unpin(&path).map_err(|error| failed("unpin", &path, &error))?;
    Ok(json!({}))
}
