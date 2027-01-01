use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use rustix::fs::AtFlags;
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::files::commands::absolute;
use super::super::files::trash::{self, MountTable};
use super::super::trash::lookup::{self, KnownTrash};
use super::commands;
use super::job::{self, Halt, JobKind, ProblemCode, Request};
use super::lane::Lane;
use super::walking::Folder;
use super::work::Work;
use crate::args;
use crate::mailbox::CmdError;
use crate::util::fingerprint::{Fingerprint, ItemId};
use crate::util::wire_path::{self, path_from_text};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct TrashedItem {
    #[serde(with = "wire_path::one")]
    pub trash: PathBuf,
    #[serde(with = "wire_path::one")]
    pub name: OsString,
    pub item: ItemId,
}

impl TrashedItem {
    #[must_use]
    pub(super) fn path(&self) -> PathBuf {
        self.trash.join("files").join(&self.name)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Refusal {
    pub code: ProblemCode,
    pub msg: String,
}

impl Refusal {
    #[must_use]
    pub(super) fn gone() -> Refusal {
        Refusal {
            code: ProblemCode::Gone,
            msg: "It isn't in the Trash any more".into(),
        }
    }

    #[must_use]
    pub(super) fn of(error: Errno) -> Refusal {
        if error == Errno::NOENT {
            return Refusal::gone();
        }
        Refusal {
            code: job::problem_code_of(error),
            msg: error.to_string(),
        }
    }

    #[must_use]
    pub(super) fn changed() -> Refusal {
        Refusal {
            code: ProblemCode::Changed,
            msg: "Another item took its place in the Trash".into(),
        }
    }
}

pub(super) struct TrashFolders {
    pub files: Folder,
    pub info: Folder,
}

impl TrashFolders {
    pub(super) fn of(trash: &KnownTrash) -> Result<TrashFolders, Refusal> {
        let root = Folder::open(&trash.path).map_err(Refusal::of)?;
        Ok(TrashFolders {
            files: root.child(OsStr::new("files")).map_err(Refusal::of)?,
            info: root.child(OsStr::new("info")).map_err(Refusal::of)?,
        })
    }

    pub(super) fn holds(&self, item: &TrashedItem) -> Result<(), Refusal> {
        let print = Fingerprint::read_at(&self.files, &item.name).map_err(Refusal::of)?;
        if print.item() != item.item {
            return Err(Refusal::changed());
        }
        Ok(())
    }

    #[must_use]
    pub(super) fn lost(&self, name: &OsStr) -> bool {
        self.files.lacks(name)
    }

    pub(super) fn drop_info(&self, name: &OsStr) -> Result<(), Errno> {
        match rustix::fs::unlinkat(&self.info, trash::info_name(name), AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

pub(super) struct OpenTrash {
    pub known: KnownTrash,
    pub folders: TrashFolders,
}

pub(super) struct OpenTrashes(BTreeMap<PathBuf, Result<OpenTrash, Refusal>>);

impl OpenTrashes {
    pub(super) fn of_items(
        work: &Work,
        known: impl Fn(&Path) -> Option<KnownTrash>,
    ) -> Result<OpenTrashes, Halt> {
        let mut trashes = BTreeMap::new();
        for item in &work.request.trashed {
            if trashes.contains_key(&item.trash) {
                continue;
            }
            work.checkpoint()?;
            let trash = known(&item.trash)
                .ok_or_else(Refusal::gone)
                .and_then(|known| {
                    let folders = TrashFolders::of(&known)?;
                    Ok(OpenTrash { known, folders })
                });
            trashes.insert(item.trash.clone(), trash);
        }
        Ok(OpenTrashes(trashes))
    }

    pub(super) fn holding(&self, item: &TrashedItem) -> Result<&OpenTrash, Refusal> {
        match self.0.get(&item.trash) {
            Some(Ok(trash)) => Ok(trash),
            Some(Err(refusal)) => Err(refusal.clone()),
            None => Err(Refusal::gone()),
        }
    }
}

pub(super) fn request(kind: JobKind, args: &Value) -> Result<Request, CmdError> {
    let (kind, trashed, sources) = match (kind, args.get("all"), args.get("trash")) {
        (JobKind::Purge, Some(Value::Bool(true)), None) => (JobKind::Empty, Vec::new(), Vec::new()),
        (JobKind::Purge, None, Some(_)) => {
            (JobKind::Empty, Vec::new(), vec![absolute(args, "trash")?])
        }
        (JobKind::Purge | JobKind::Restore, None, None) => {
            let trashed = items(args)?;
            let sources = trashed.iter().map(TrashedItem::path).collect();
            (kind, trashed, sources)
        }
        _ => {
            return Err(CmdError::bad_request(
                "one of items, all: true, or trash".into(),
            ));
        }
    };
    Ok(Request {
        kind,
        sources,
        into: None,
        window: commands::window(args)?,
        on_clash: commands::on_clash(args)?,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed,
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    })
}

fn items(args: &Value) -> Result<Vec<TrashedItem>, CmdError> {
    let wrong =
        || CmdError::bad_request("items: [{trash, trash_name, device, inode, born}]".into());
    let listed = args
        .get("items")
        .and_then(Value::as_array)
        .filter(|listed| !listed.is_empty())
        .ok_or_else(wrong)?;
    listed
        .iter()
        .map(|row| {
            let name = path_from_text(args::text(row, "trash_name")?);
            let number = |key: &str| row.get(key).and_then(Value::as_u64).ok_or_else(wrong);
            Ok(TrashedItem {
                trash: absolute(row, "trash")?,
                name: one_name(&name).ok_or_else(wrong)?,
                item: ItemId {
                    device: number("device")?,
                    inode: number("inode")?,
                    born: Option::deserialize(row.get("born").unwrap_or(&Value::Null))
                        .map_err(|_| wrong())?,
                },
            })
        })
        .collect()
}

fn one_name(name: &Path) -> Option<OsString> {
    let mut parts = name.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(only)), None) if only == name.as_os_str() => {
            Some(only.to_os_string())
        }
        _ => None,
    }
}

fn not_a_trash(trash: &Path) -> CmdError {
    CmdError::bad_request(format!("{} isn't a Trash of yours", trash.display()))
}

pub(super) fn admitted(request: &Request) -> Result<Option<Lane>, CmdError> {
    let table = MountTable::read();
    if request.kind == JobKind::Empty {
        let Some(trash) = request.sources.first() else {
            return Ok(None);
        };
        lookup::known(&table, trash).ok_or_else(|| not_a_trash(trash))?;
        let device = trash
            .symlink_metadata()
            .map_err(|_| not_a_trash(trash))?
            .dev();
        return Ok(Some(Lane {
            source_device: device,
            target_device: device,
            archive: None,
        }));
    }
    let mut checked: Vec<&Path> = Vec::new();
    for item in &request.trashed {
        if !checked.contains(&item.trash.as_path()) {
            lookup::known(&table, &item.trash).ok_or_else(|| not_a_trash(&item.trash))?;
            checked.push(&item.trash);
        }
        let held = Fingerprint::read(&item.path()).is_ok_and(|print| print.item() == item.item);
        if !held {
            return Err(CmdError::not_found(format!(
                "{} isn't in the Trash any more",
                item.name.to_string_lossy()
            )));
        }
    }
    Ok(request.trashed.first().map(|first| Lane {
        source_device: first.item.device,
        target_device: first.item.device,
        archive: None,
    }))
}
