use mars_store_catalog::CatalogError;
use thiserror::Error;

use super::super::pacman_print::PrintError;
use super::super::private_sync::SyncError;
use crate::aur::AurPlanError;
use crate::aur::PinError;
use crate::aur::RpcError;
use crate::pacman::PackageDbsError;

pub(super) const SYSTEM_ROOT: &str = "/";

#[derive(Debug, Error)]
pub(crate) enum AskError {
    #[error("a plan is for install, install_anyway, remove, packages, update_all or repair")]
    UnknownKind,
    #[error("installing or removing needs an app id")]
    NoTarget,
    #[error("a packages plan needs a title and package names to install or to remove")]
    NoPackages,
    #[error("the Store has no app {0}")]
    UnknownApp(String),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
}

#[derive(Debug, Error)]
pub(crate) enum PlanError {
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error(transparent)]
    Pacman(#[from] PrintError),
    #[error("reading pacman's databases: {0}")]
    Dbs(#[from] PackageDbsError),
    #[error("checking free space on {SYSTEM_ROOT}: {0}")]
    Space(rustix::io::Errno),
    #[error(transparent)]
    Aur(#[from] AurPlanError),
}

impl AskError {
    #[must_use]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            AskError::UnknownKind | AskError::NoTarget | AskError::NoPackages => "bad_request",
            AskError::UnknownApp(_) => "not_found",
            AskError::Catalog(_) => "failed",
        }
    }
}

impl PlanError {
    #[must_use]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            PlanError::Sync(SyncError::Offline)
            | PlanError::Aur(AurPlanError::Rpc(RpcError::Offline(_))) => "unavailable",
            PlanError::Sync(_) | PlanError::Aur(AurPlanError::Pin(PinError::Clone { .. })) => {
                "download_failed"
            }
            PlanError::Pacman(PrintError::Refused(_)) => "pacman_failed",
            PlanError::Aur(AurPlanError::NotInAur(_) | AurPlanError::Unresolvable { .. }) => {
                "not_found"
            }
            PlanError::Pacman(_) | PlanError::Dbs(_) | PlanError::Space(_) | PlanError::Aur(_) => {
                "failed"
            }
        }
    }

    #[must_use]
    pub(crate) fn message(&self) -> String {
        match self {
            PlanError::Sync(SyncError::Offline) => {
                "Can't work out the changes while offline.".to_string()
            }
            PlanError::Pacman(PrintError::Refused(said)) => {
                format!("Couldn't work out the changes: {said}")
            }
            other => format!("Couldn't work out the changes: {other}"),
        }
    }
}
