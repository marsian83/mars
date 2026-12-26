use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use thiserror::Error;

use super::build_claim::BuildClaim;
use super::building::{self, BuildError, BuildRequest, ReadyMade, Recolour};
use super::catalog::{ReadySource, Recolouring};
use super::fetching::{FetchFailure, Fetcher, Remote};
use super::look::Look;
use super::places::Places;
use super::unpacking::{self, Layout, UnpackError};
use crate::mailbox::CmdError;

const ARCHIVE_MAX_BYTES: u64 = 96 * 1024 * 1024;
const REPO_ARCHIVE_EXTENSION: &str = "tar.gz";
const RELEASE_ARCHIVE_EXTENSION: &str = "archive";
const FROM_REPO: &str = "repo";
const FROM_RELEASE: &str = "release";

#[derive(Debug, Error)]
pub(super) enum InstallError {
    #[error("Couldn't reach the server for {theme}. Check your internet connection.")]
    Offline { theme: String },
    #[error("{theme} couldn't be downloaded.")]
    Download { theme: String },
    #[error(transparent)]
    Unpack(#[from] UnpackError),
    #[error(transparent)]
    Build(#[from] BuildError),
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{} has no {shape} pointer", folder.display())]
    NoReadyShape {
        folder: PathBuf,
        shape: &'static str,
    },
    #[error("a newer pointer was tried")]
    Superseded,
    #[error("building the pointer stopped: {0}")]
    Stopped(#[from] tokio::task::JoinError),
}

impl From<InstallError> for CmdError {
    fn from(error: InstallError) -> CmdError {
        match error {
            InstallError::Offline { .. } => CmdError::unreachable(error.to_string()),
            _ => CmdError::new("failed", error.to_string()),
        }
    }
}

#[must_use]
pub(super) fn not_fetched(failure: FetchFailure, theme: &str) -> InstallError {
    let theme = theme.to_string();
    match failure {
        FetchFailure::Offline => InstallError::Offline { theme },
        FetchFailure::Failed | FetchFailure::NotKept | FetchFailure::Stopped => {
            InstallError::Download { theme }
        }
    }
}

pub(super) struct Install {
    pub look: Look,
    pub places: Places,
    pub work: PathBuf,
    pub fetcher: Fetcher,
    pub superseded: Arc<AtomicBool>,
}

impl Install {
    fn still_wanted(&self) -> Result<(), InstallError> {
        if self.superseded.load(Ordering::Relaxed) {
            Err(InstallError::Superseded)
        } else {
            Ok(())
        }
    }
}

#[must_use]
pub(super) fn recolour_of(recolouring: &Recolouring) -> Recolour {
    Recolour {
        fill: recolouring.fill.rgb(),
        outline: recolouring.outline.rgb(),
        ring: recolouring.ring.rgb(),
    }
}

pub(super) async fn installed(install: &Install) -> Result<(), InstallError> {
    let name = install.look.install_name();
    let into = install.places.icons.join(&name);
    let claim = BuildClaim::claimed(&name).await;
    if drawn_size(&into).await == Some(install.look.size.px()) {
        return Ok(());
    }
    let request = match install.look.vendored() {
        Some(vendored) => BuildRequest {
            name,
            drawings: Some(vendored.drawings.clone()),
            ready: ReadyMade::Shapes(vendored.shapes.clone()),
            recolour: install.look.recolouring.as_ref().map(recolour_of),
            size: install.look.size.px(),
        },
        None => downloaded_request(install).await?,
    };
    install.still_wanted()?;
    let icons = &install.places.icons;
    tokio::fs::create_dir_all(icons)
        .await
        .map_err(|source| InstallError::Io {
            path: icons.clone(),
            source,
        })?;
    let work = install.work.clone();
    tokio::task::spawn_blocking(move || {
        let built = building::build(&request, &into);
        work_removed(&work);
        drop(claim);
        built
    })
    .await??;
    Ok(())
}

fn work_removed(work: &Path) {
    match fs::remove_dir_all(work) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => log::warn!("{}: {error}", work.display()),
    }
}

pub(super) async fn drawn_size(theme: &Path) -> Option<u32> {
    let theme = theme.to_path_buf();
    tokio::task::spawn_blocking(move || building::drawn_size(&theme))
        .await
        .ok()
        .flatten()
}

pub(super) async fn is_folder(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|metadata| metadata.is_dir())
}

async fn downloaded_request(install: &Install) -> Result<BuildRequest, InstallError> {
    let look = &install.look;
    let archives = Archives {
        fetcher: &install.fetcher,
        folder: &install.places.archives,
        theme: &look.theme.name,
    };
    let unpacked =
        colour_unpacked(&archives, look, Wanted::DrawingsAndReady, &install.work).await?;
    Ok(BuildRequest {
        name: look.install_name(),
        drawings: unpacked.drawings,
        ready: ReadyMade::Xcursors(unpacked.ready),
        recolour: look.recolouring.as_ref().map(recolour_of),
        size: look.size.px(),
    })
}

pub(super) struct Archives<'fetch> {
    pub fetcher: &'fetch Fetcher,
    pub folder: &'fetch Path,
    pub theme: &'fetch str,
}

impl Archives<'_> {
    async fn fetched(&self, url: &str, extension: &str) -> Result<PathBuf, InstallError> {
        let remote = Remote::kept_in(self.folder, url, extension, ARCHIVE_MAX_BYTES);
        self.fetcher
            .fetched(remote)
            .await
            .map_err(|failure| not_fetched(failure, self.theme))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wanted {
    DrawingsAndReady,
    ReadyOnly,
}

pub(super) struct Unpacked {
    pub drawings: Option<PathBuf>,
    pub ready: PathBuf,
}

pub(super) async fn colour_unpacked(
    archives: &Archives<'_>,
    look: &Look,
    wanted: Wanted,
    work: &Path,
) -> Result<Unpacked, InstallError> {
    let drawings = match wanted {
        Wanted::DrawingsAndReady => look.colour.drawings.as_deref(),
        Wanted::ReadyOnly => None,
    };
    let in_repo_ready = match &look.colour.ready {
        ReadySource::Local { cursors, .. } => {
            return Ok(Unpacked {
                drawings: None,
                ready: cursors.clone(),
            });
        }
        ReadySource::InRepo { path } => Some(path.as_str()),
        ReadySource::Release { .. } => None,
    };
    let from_repo = work.join(FROM_REPO);
    let from_release = work.join(FROM_RELEASE);
    let repo_folders = unpacking::top_folders(drawings.into_iter().chain(in_repo_ready));
    let repo = async {
        if repo_folders.is_empty() {
            return Ok(());
        }
        let archive = archives
            .fetched(&look.theme.repo_archive(), REPO_ARCHIVE_EXTENSION)
            .await?;
        unpacking::unpacked(
            &archive,
            &from_repo,
            &repo_folders,
            Layout::UnderOneTopFolder,
        )
        .await?;
        Ok::<(), InstallError>(())
    };
    let release = async {
        let ReadySource::Release { url, path } = &look.colour.ready else {
            return Ok(());
        };
        let archive = archives.fetched(url, RELEASE_ARCHIVE_EXTENSION).await?;
        unpacking::unpacked(
            &archive,
            &from_release,
            std::slice::from_ref(path),
            Layout::AsListed,
        )
        .await?;
        Ok::<(), InstallError>(())
    };
    tokio::try_join!(repo, release)?;
    let ready = match &look.colour.ready {
        ReadySource::Release { path, .. } => from_release.join(path),
        ReadySource::InRepo { path } => from_repo.join(path),
        ReadySource::Local { .. } => unreachable!("a local theme was ready without a download"),
    };
    Ok(Unpacked {
        drawings: drawings.map(|folder| from_repo.join(folder)),
        ready,
    })
}
