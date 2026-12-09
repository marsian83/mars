use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::choice::Effective;
use crate::mailbox::CmdError;
use crate::util::xdg;

mod placement;
mod placing;
mod slot;
mod sweep;

use placing::{PlacingJob, all_fetched};
use sweep::swept;

pub(super) use placement::Placement;
pub(super) use slot::Slot;

const STEREO: &str = "stereo";
const VARIANTS: &str = "variants";
const INDEX_THEME: &str = "index.theme";
const INDEX: &str = "[Sound Theme]\nName=mars\nInherits=freedesktop\nDirectories=stereo\n\n[stereo]\nOutputProfile=stereo\n";
const PLACEMENT_FILE: &str = "sources.json";
const INCOMING: &str = "incoming";

#[must_use]
pub(super) fn sounds_folder() -> PathBuf {
    xdg::data().join("sounds/mars")
}

pub(super) struct Job {
    pub folder: PathBuf,
    pub before: Placement,
    pub effective: Effective,
}

fn io_failure(path: &Path) -> impl FnOnce(io::Error) -> CmdError + '_ {
    move |error| CmdError::new("failed", format!("{}: {error}", path.display()))
}

pub(super) async fn applied(
    job: Job,
    commit: impl Future<Output = Result<(), CmdError>>,
) -> Result<Placement, CmdError> {
    let folder = job.folder.clone();
    let before = job.before.clone();
    let sounding = tokio::task::spawn_blocking(move || before.sounding(&folder))
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    let staged = match all_fetched(&job.folder, sounding.to_fetch(&job.effective)).await {
        Ok(staged) => staged,
        Err(error) => {
            swept(&job.folder, &job.before).await;
            return Err(error);
        }
    };
    if let Err(error) = commit.await {
        swept(&job.folder, &job.before).await;
        return Err(error);
    }
    let after = Placement::after(&job.effective);
    let placing = PlacingJob {
        folder: job.folder,
        staged,
        effective: job.effective,
        after: after.clone(),
    };
    tokio::task::spawn_blocking(move || placing.placed())
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))??;
    Ok(after)
}

fn bytes_in(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.metadata().ok())
        .filter(fs::Metadata::is_file)
        .map(|meta| meta.len())
        .sum()
}

#[must_use]
pub(super) fn bytes_on_disk(folder: &Path) -> u64 {
    let variant_dirs: Vec<PathBuf> = fs::read_dir(folder.join(VARIANTS))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    bytes_in(&folder.join(STEREO)) + variant_dirs.iter().map(|dir| bytes_in(dir)).sum::<u64>()
}
