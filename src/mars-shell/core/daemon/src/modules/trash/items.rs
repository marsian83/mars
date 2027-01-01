use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::super::files::listing::{self, Entry, Readers};
use super::super::files::mime::MimeDb;
use super::super::files::thumbs::ThumbnailCache;
use super::super::files::trash;
use super::info::{self, TrashInfo};
use super::roots::Root;
use crate::util::fingerprint::{Fingerprint, ItemId};
use crate::util::wire_path::wire_path;
use crate::util::xdg;

#[derive(Clone, Debug)]
pub(super) struct Item {
    pub trash_name: OsString,
    pub entry: Entry,
    pub info: Option<TrashInfo>,
    pub id: ItemId,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Depth {
    #[default]
    Count,
    Rows,
}

#[derive(Clone, Debug)]
pub(super) enum Kept {
    Counted,
    Row(Box<Item>),
}

#[derive(Default)]
pub(super) struct TrashListing {
    pub trash: Option<PathBuf>,
    pub waited_for: Option<PathBuf>,
    pub items: BTreeMap<OsString, Kept>,
    pub truncated: bool,
    pub depth: Depth,
}

impl TrashListing {
    pub(super) fn forget_rows(&mut self) {
        self.depth = Depth::Count;
        for kept in self.items.values_mut() {
            *kept = Kept::Counted;
        }
    }

    pub(super) fn rows(&self) -> impl Iterator<Item = &Item> {
        self.items.values().filter_map(|kept| match kept {
            Kept::Row(item) => Some(item.as_ref()),
            Kept::Counted => None,
        })
    }
}

pub(super) struct Reader {
    mime: OnceLock<MimeDb>,
    thumbs: ThumbnailCache,
    zone: TimeZone,
}

impl Reader {
    #[must_use]
    pub(super) fn load() -> Reader {
        Reader {
            mime: OnceLock::new(),
            thumbs: ThumbnailCache::shared(),
            zone: TimeZone::system(),
        }
    }

    #[must_use]
    pub(super) fn at(&self, depth: Depth) -> Reading<'_> {
        Reading {
            reader: self,
            depth,
        }
    }

    fn item(&self, trash: &Path, root: &Root, name: &OsStr) -> Option<Item> {
        let files = trash.join("files");
        let id = Fingerprint::read(&files.join(name)).ok()?.item();
        let info_file = trash.join("info").join(trash::info_name(name));
        let info = info::read(&info_file, root, &self.zone);
        let shown_name = info
            .as_ref()
            .and_then(|info| info.original.as_deref())
            .and_then(Path::file_name)
            .unwrap_or(name)
            .to_string_lossy()
            .into_owned();
        let readers = Readers {
            mime: self.mime.get_or_init(MimeDb::load),
            thumbs: &self.thumbs,
        };
        let entry = readers.entry_as(&files, name, &shown_name).ok()?;
        Some(Item {
            trash_name: name.to_os_string(),
            entry,
            info,
            id,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Reading<'reader> {
    reader: &'reader Reader,
    depth: Depth,
}

impl Reading<'_> {
    #[must_use]
    pub(super) fn whole(self, root: &Root, answered: impl FnOnce()) -> TrashListing {
        let found = trash::trash_folder_if_present(&root.place());
        answered();
        let Some(trash) = found else {
            return TrashListing {
                waited_for: root.trash_to_wait_for(),
                depth: self.depth,
                ..TrashListing::default()
            };
        };
        let mut listing = TrashListing {
            waited_for: root.watched().then(|| trash.clone()),
            depth: self.depth,
            ..TrashListing::default()
        };
        let Ok(found) = fs::read_dir(trash.join("files")) else {
            listing.trash = Some(trash);
            return listing;
        };
        for found in found.flatten() {
            let name = found.file_name();
            if listing.items.len() == listing::MOST_ROWS {
                listing.truncated = true;
                break;
            }
            let kept = match self.depth {
                Depth::Count => Some(Kept::Counted),
                Depth::Rows => self.row_of(&trash, root, &name),
            };
            if let Some(kept) = kept {
                listing.items.insert(name, kept);
            }
        }
        listing.trash = Some(trash);
        listing
    }

    #[must_use]
    pub(super) fn named(
        self,
        trash: &Path,
        root: &Root,
        names: &[OsString],
        answered: impl FnOnce(),
    ) -> Vec<(OsString, Option<Kept>)> {
        let found = trash.symlink_metadata();
        answered();
        if found.is_err() {
            return names.iter().map(|name| (name.clone(), None)).collect();
        }
        names
            .iter()
            .map(|name| {
                let kept = match self.depth {
                    Depth::Count => is_in(trash, name).then_some(Kept::Counted),
                    Depth::Rows => self.row_of(trash, root, name),
                };
                (name.clone(), kept)
            })
            .collect()
    }

    fn row_of(self, trash: &Path, root: &Root, name: &OsStr) -> Option<Kept> {
        self.reader
            .item(trash, root, name)
            .map(|item| Kept::Row(Box::new(item)))
    }
}

fn is_in(trash: &Path, name: &OsStr) -> bool {
    trash.join("files").join(name).symlink_metadata().is_ok()
}

impl Item {
    #[must_use]
    pub(super) fn path(&self, trash: &Path) -> PathBuf {
        trash.join("files").join(&self.trash_name)
    }

    #[must_use]
    pub(super) fn row(&self, trash: &Path, root: &Root) -> Value {
        let path = self.path(trash);
        let original = self.info.as_ref().and_then(|info| info.original.as_deref());
        let deleted = self
            .info
            .as_ref()
            .and_then(|info| info.deleted)
            .map(jiff::Timestamp::as_millisecond);
        let mut row = self.entry.row(&trash.join("files"), true);
        row["id"] = json!(wire_path(&path));
        row["path"] = json!(wire_path(&path));
        row["original"] = json!(original.map(wire_path));
        row["original_folder"] = json!(original.and_then(Path::parent).map(xdg::tilde));
        row["deleted"] = json!(deleted);
        row["drive"] = json!(root.drive_label());
        row["orphan"] = json!(self.info.is_none());
        row["trash"] = json!(wire_path(trash));
        row["trash_name"] = json!(wire_path(Path::new(&self.trash_name)));
        row["device"] = json!(self.id.device);
        row["inode"] = json!(self.id.inode);
        row["born"] = json!(self.id.born);
        row
    }
}
