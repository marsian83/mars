use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::super::catalog::{Catalog, PointerTheme};
use super::super::importing;
use super::{CURSORS, name_in, theme};
use crate::mailbox::CmdError;
use crate::util;

const TRIAL: &str = ".trial";
const PREFIX: &str = "imported-";
const RANDOM_DIGITS: usize = 16;

pub(in crate::modules::pointer) struct Archive {
    id: String,
    name: String,
    folder: PathBuf,
}

impl Archive {
    pub(in crate::modules::pointer) async fn clear_interrupted(root: &Path) {
        let Ok(mut entries) = tokio::fs::read_dir(root).await else {
            return;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix('.'))
                .is_some_and(import_id)
                && entry.file_type().await.is_ok_and(|kind| kind.is_dir())
            {
                remove(&entry.path()).await;
            }
        }
    }

    pub(in crate::modules::pointer) async fn stage(
        path: &Path,
        root: &Path,
    ) -> Result<Self, CmdError> {
        let id = format!("{PREFIX}{}", util::random_hex());
        let folder = root.join(format!(".{id}"));
        tokio::fs::create_dir_all(root)
            .await
            .map_err(|error| failed(&error))?;
        tokio::fs::create_dir(&folder)
            .await
            .map_err(|error| failed(&error))?;
        let name = match importing::stage(path, &folder).await {
            Ok(name) => name,
            Err(error) => {
                remove(&folder).await;
                return Err(CmdError::new("failed", error.to_string()));
            }
        };
        Ok(Self { id, name, folder })
    }

    pub(in crate::modules::pointer) async fn discard(self) {
        remove(&self.folder).await;
    }
}

fn failed(error: &io::Error) -> CmdError {
    CmdError::new("failed", error.to_string())
}

fn import_id(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .is_some_and(|s| s.len() == RANDOM_DIGITS && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

async fn remove(folder: &Path) {
    if let Err(error) = tokio::fs::remove_dir_all(folder).await {
        log::warn!("discarding an imported pointer theme: {error}");
    }
}

fn imported(id: &str, name: String, folder: &Path) -> PointerTheme {
    theme(id.into(), name, folder.join(CURSORS), id.into(), true)
}

#[derive(Default)]
pub(in crate::modules::pointer) struct Pending(BTreeSet<String>);

impl Pending {
    pub(in crate::modules::pointer) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn read(root: &Path, catalog: &mut Catalog) -> Self {
        let mut pending = Self::default();
        let Ok(entries) = fs::read_dir(root) else {
            return pending;
        };
        let mut themes = Vec::new();
        for entry in entries.flatten() {
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            if !import_id(&id) || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let folder = entry.path();
            let Some(name) = name_in(&folder) else {
                continue;
            };
            if !folder.join(CURSORS).is_dir() {
                continue;
            }
            themes.push(imported(&id, name, &folder));
            if folder.join(TRIAL).is_file() {
                pending.0.insert(id);
            }
        }
        themes.sort_by_cached_key(|theme| theme.name.to_lowercase());
        catalog.include(themes);
        pending
    }

    pub(in crate::modules::pointer) async fn offer(
        &mut self,
        staged: Archive,
        root: &Path,
    ) -> Result<PointerTheme, CmdError> {
        let into = root.join(&staged.id);
        let moved = async {
            tokio::fs::write(staged.folder.join(TRIAL), []).await?;
            tokio::fs::rename(&staged.folder, &into).await
        }
        .await;
        if let Err(error) = moved {
            staged.discard().await;
            return Err(failed(&error));
        }
        self.0.insert(staged.id.clone());
        Ok(imported(&staged.id, staged.name, &into))
    }

    pub(in crate::modules::pointer) async fn settle(
        &mut self,
        catalog: &mut Catalog,
        root: &Path,
        saved: &str,
        keep: &[&str],
    ) {
        for id in self.0.clone() {
            let folder = root.join(&id);
            if id == saved {
                if let Err(error) = tokio::fs::remove_file(folder.join(TRIAL)).await {
                    log::warn!("keeping an imported pointer theme: {error}");
                    continue;
                }
            } else if keep.contains(&id.as_str()) {
                continue;
            } else {
                remove(&folder).await;
                catalog.forget(&id);
            }
            self.0.remove(&id);
        }
    }
}
