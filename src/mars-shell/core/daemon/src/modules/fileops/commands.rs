use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::files::commands::{absolute, entries};
use super::super::files::naming;
use super::super::props::request::Request as PermissionsRequest;
use super::archive_edits;
use super::job::{ClashAnswer, JobId, JobKind, Request};
use super::placing;
use super::trashed;
use super::undo::Undoable;
use crate::args;
use crate::mailbox::CmdError;
use crate::util::fingerprint::Fingerprint;
use crate::util::wire_path::wire_path;

const NEW_TEXT_FILE: &str = "New text file.txt";
const NEW_FILE_MODE: u32 = 0o666;
const PERMISSION_BITS: u32 = 0o777;

pub(super) fn request(kind: JobKind, args: &Value) -> Result<Request, CmdError> {
    let (sources_key, into) = match kind {
        JobKind::Copy | JobKind::Move | JobKind::Link | JobKind::Extract => {
            ("sources", Some(absolute(args, "into")?))
        }
        JobKind::Duplicate | JobKind::Compress => ("sources", None),
        JobKind::Trash | JobKind::Delete | JobKind::Undo | JobKind::Rename => ("paths", None),
        JobKind::Restore | JobKind::Purge | JobKind::Empty => return trashed::request(kind, args),
        JobKind::Permissions => return permissions_request(args),
        JobKind::ArchiveEdit => return archive_edits::rename_request(args),
    };
    Ok(Request {
        kind,
        sources: entries(args, sources_key)?,
        into,
        window: window(args)?,
        on_clash: on_clash(args)?,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: kind == JobKind::Extract && reveal(args)?,
    })
}

fn permissions_request(args: &Value) -> Result<Request, CmdError> {
    let permissions = PermissionsRequest::parse(args)?;
    if permissions.recursive.is_none() {
        return Err(CmdError::bad_request(
            "recursive: a level for owner, group and other (one item changes with props.permissions)"
                .into(),
        ));
    }
    Ok(Request {
        kind: JobKind::Permissions,
        sources: entries(args, "paths")?,
        into: None,
        window: window(args)?,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: Some(permissions),
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    })
}

pub(super) fn on_clash(args: &Value) -> Result<Option<ClashAnswer>, CmdError> {
    match args::optional_text(args, "on_clash")? {
        None | Some("ask") => Ok(None),
        Some(answer) => clash_answer(answer, "on_clash").map(Some),
    }
}

fn reveal(args: &Value) -> Result<bool, CmdError> {
    match args.get("reveal") {
        None | Some(Value::Null) => Ok(false),
        Some(_) => args::flag(args, "reveal"),
    }
}

pub(super) fn window(args: &Value) -> Result<Option<String>, CmdError> {
    Ok(args::optional_text(args, "window")?.map(str::to_string))
}

pub(super) fn clash_answer(text: &str, key: &str) -> Result<ClashAnswer, CmdError> {
    text.parse()
        .map_err(|_| CmdError::bad_request(format!("{key}: replace, keep_both or skip")))
}

pub(super) fn job_id(args: &Value) -> Result<JobId, CmdError> {
    args::text(args, "job")?
        .parse()
        .map_err(|_| CmdError::bad_request("job: a job id".into()))
}

fn checked_name<'args>(args: &'args Value, key: &str) -> Result<&'args str, CmdError> {
    let name = args::text(args, key)?;
    match naming::problem(OsStr::new(name)) {
        Some(problem) => Err(CmdError::bad_request(format!(
            "{key}: {}",
            problem.as_str()
        ))),
        None => Ok(name),
    }
}

pub(super) struct Made {
    pub path: PathBuf,
    pub window: Option<String>,
    pub item: Option<Undoable>,
}

impl Made {
    fn new(path: PathBuf, folder: bool, window: Option<String>) -> Made {
        let item = Fingerprint::read(&path).ok().map(|print| Undoable::Made {
            path: path.clone(),
            print,
            folder,
        });
        Made { path, window, item }
    }

    pub(super) fn reply(&self, undo: Option<&str>) -> Value {
        json!({"path": wire_path(&self.path), "undo": undo})
    }
}

fn failed_in(folder: &Path, error: &io::Error) -> CmdError {
    if error.kind() == io::ErrorKind::AlreadyExists {
        return CmdError::new("exists", "That name is already here".into());
    }
    CmdError::new(
        "failed",
        format!("Couldn't make it in {}: {error}", folder.display()),
    )
}

#[must_use]
pub(super) fn making_places(args: &Value) -> Vec<PathBuf> {
    ["folder", "template"]
        .into_iter()
        .filter_map(|key| absolute(args, key).ok())
        .collect()
}

pub(super) fn new_folder(args: &Value) -> Result<Made, CmdError> {
    let folder = absolute(args, "folder")?;
    let window = window(args)?;
    let path = if args.get("name").is_none_or(Value::is_null) {
        placing::made_under_free_name(&folder, OsStr::new(naming::NEW_FOLDER), |path| {
            fs::create_dir(path)
        })
        .map(|(path, ())| path)
    } else {
        let path = folder.join(checked_name(args, "name")?);
        fs::create_dir(&path).map(|()| path)
    }
    .map_err(|error| failed_in(&folder, &error))?;
    Ok(Made::new(path, true, window))
}

pub(super) fn new_file(args: &Value) -> Result<Made, CmdError> {
    let folder = absolute(args, "folder")?;
    let window = window(args)?;
    let template = match args::optional_text(args, "template")? {
        Some(_) => Some(Template::open(absolute(args, "template")?)?),
        None => None,
    };
    let mode = template
        .as_ref()
        .map_or(NEW_FILE_MODE, |template| template.mode);
    let create = |path: &Path| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(path)
    };
    let created = if args.get("name").is_none_or(Value::is_null) {
        let wanted = template
            .as_ref()
            .and_then(|template| template.path.file_name())
            .unwrap_or(OsStr::new(NEW_TEXT_FILE));
        placing::made_under_free_name(&folder, wanted, create)
    } else {
        let path = folder.join(checked_name(args, "name")?);
        create(&path).map(|file| (path, file))
    };
    let (path, mut file) = created.map_err(|error| failed_in(&folder, &error))?;
    if let Some(mut template) = template
        && let Err(error) = io::copy(&mut template.file, &mut file)
    {
        drop(file);
        return Err(template.copy_failed(&path, &error));
    }
    drop(file);
    Ok(Made::new(path, false, window))
}

struct Template {
    path: PathBuf,
    file: fs::File,
    mode: u32,
}

impl Template {
    fn open(path: PathBuf) -> Result<Template, CmdError> {
        let opened = fs::File::open(&path).and_then(|file| {
            let mode = file.metadata()?.permissions().mode() & PERMISSION_BITS;
            Ok((file, mode))
        });
        match opened {
            Ok((file, mode)) => Ok(Template { path, file, mode }),
            Err(error) => Err(CmdError::new(
                "failed",
                format!("Couldn't read the template {}: {error}", path.display()),
            )),
        }
    }

    fn copy_failed(&self, made: &Path, error: &io::Error) -> CmdError {
        let left = match fs::remove_file(made) {
            Ok(()) => String::new(),
            Err(_) => format!("; {} is left half made", made.display()),
        };
        CmdError::new(
            "failed",
            format!(
                "Couldn't copy the template {}: {error}{left}",
                self.path.display()
            ),
        )
    }
}
