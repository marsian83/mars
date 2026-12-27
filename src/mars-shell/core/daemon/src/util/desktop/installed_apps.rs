use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use super::AppIndex;
use super::{data_dirs, languages, path_dirs};

pub const INSTALLED_APPS_TOPIC: &str = "apps.installed";

struct IndexRead {
    folders_changed_at: Vec<Option<SystemTime>>,
    index: Arc<AppIndex>,
}

static INSTALLED_APPS: Mutex<Option<IndexRead>> = Mutex::new(None);

#[must_use]
pub fn installed_apps() -> Arc<AppIndex> {
    let dirs = data_dirs();
    let folders_changed_at = application_folders_changed_at(&dirs);
    let mut last_read = INSTALLED_APPS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(read) = last_read
        .as_ref()
        .filter(|read| read.folders_changed_at == folders_changed_at)
    {
        return Arc::clone(&read.index);
    }
    let index = Arc::new(AppIndex::read(&dirs, &languages(), &path_dirs()));
    *last_read = Some(IndexRead {
        folders_changed_at,
        index: Arc::clone(&index),
    });
    index
}

pub fn forget_installed_apps() {
    *INSTALLED_APPS
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
}

#[must_use]
pub fn application_folders_changed_at(dirs: &[PathBuf]) -> Vec<Option<SystemTime>> {
    dirs.iter()
        .map(|dir| {
            fs::metadata(dir.join("applications"))
                .and_then(|metadata| metadata.modified())
                .ok()
        })
        .collect()
}
