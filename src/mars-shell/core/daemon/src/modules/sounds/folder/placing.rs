use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::{Path, PathBuf};

use super::super::catalog::Source;
use super::super::choice::Effective;
use super::super::fetching::{self, Order};
use super::placement::{Missing, Placement};
use super::slot::Slot;
use super::sweep::sweep;
use super::{INCOMING, INDEX, INDEX_THEME, PLACEMENT_FILE, STEREO, io_failure};
use crate::mailbox::CmdError;

pub(super) struct Staged {
    slot: Slot,
    file: PathBuf,
}

pub(super) async fn all_fetched(
    folder: &Path,
    missing: Vec<Missing>,
) -> Result<Vec<Staged>, CmdError> {
    let mut staged = Vec::new();
    let mut orders = Vec::new();
    for missing in missing {
        let dir = missing.slot.dir(folder);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(io_failure(&dir))?;
        let file = dir.join(format!(".{}.{INCOMING}", missing.slot.stem()));
        orders.push(Order {
            label: missing.slot.label(&missing.theme),
            remote: missing.remote,
            into: file.clone(),
        });
        staged.push(Staged {
            slot: missing.slot,
            file,
        });
    }
    fetching::fetched_all(orders).await?;
    Ok(staged)
}

pub(super) struct PlacingJob {
    pub(super) folder: PathBuf,
    pub(super) staged: Vec<Staged>,
    pub(super) effective: Effective,
    pub(super) after: Placement,
}

impl PlacingJob {
    pub(super) fn placed(self) -> Result<(), CmdError> {
        let stereo = self.folder.join(STEREO);
        fs::create_dir_all(&stereo).map_err(io_failure(&stereo))?;
        for staged in &self.staged {
            let Some(placed) = self.after.0.get(&staged.slot) else {
                continue;
            };
            let into = staged.slot.dir(&self.folder).join(&placed.file);
            fs::rename(&staged.file, &into).map_err(io_failure(&into))?;
        }
        for (event, chosen) in &self.effective.0 {
            let slot = Slot::Main(*event);
            let (Source::Installed(path), Some(placed)) = (&chosen.source, self.after.0.get(&slot))
            else {
                continue;
            };
            linked(path, &slot.dir(&self.folder).join(&placed.file))?;
        }
        written_if_changed(&self.folder.join(INDEX_THEME), INDEX)?;
        written_if_changed(
            &self.folder.join(PLACEMENT_FILE),
            &self.after.as_json().to_string(),
        )?;
        sweep(&self.folder, &self.after);
        Ok(())
    }
}

fn linked(target: &Path, link: &Path) -> Result<(), CmdError> {
    if fs::read_link(link).is_ok_and(|current| current == target) {
        return Ok(());
    }
    let fresh = fetching::with_suffix(link, INCOMING);
    unix_fs::symlink(target, &fresh).map_err(io_failure(&fresh))?;
    fs::rename(&fresh, link).map_err(io_failure(link))
}

fn written_if_changed(path: &Path, text: &str) -> Result<(), CmdError> {
    if fs::read_to_string(path).is_ok_and(|current| current == text) {
        return Ok(());
    }
    let fresh = fetching::with_suffix(path, INCOMING);
    fs::write(&fresh, text).map_err(io_failure(&fresh))?;
    fs::rename(&fresh, path).map_err(io_failure(path))
}
