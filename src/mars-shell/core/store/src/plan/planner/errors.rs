use std::io;

use mars_store_catalog::CatalogError;
use thiserror::Error;

use super::super::pacman_print::PrintError;
use super::super::private_sync::SyncError;
use super::blockers;
use super::blockers::Blocked;
use super::change::Change;
use crate::aur;
use crate::aur::AurPlanError;
use crate::aur::PinError;
use crate::aur::RpcError;
use crate::aur::vaur::VerificationError;
use crate::pacman::PackageDbs;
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
    #[error(transparent)]
    Vaur(#[from] VerificationError),
    #[error(transparent)]
    Blocked(Blocked),
    #[error("linking pacman's database: {0}")]
    Without(io::Error),
    #[error(transparent)]
    Replace(#[from] ReplaceError),
    #[error(transparent)]
    Choice(#[from] ChoiceError),
}

#[derive(Debug, Error, PartialEq, Eq)]
pub(crate) enum ChoiceError {
    #[error("The Store couldn't read that choice. Try again.")]
    Unreadable,
    #[error("This list of updates is too old. Close it, then choose Update all again.")]
    PlanGone,
    #[error("Only Update all can take updates from the AUR.")]
    NotUpdateAll,
    #[error("The AUR is still being checked. Try again in a moment.")]
    StillChecking,
    #[error("{0} isn't in this list of updates. Close it, then choose Update all again.")]
    UnknownUpdate(String),
    #[error("{update} can't be updated without {needs}. Select them together, or leave both out.")]
    NeedsAnother { update: String, needs: String },
    #[error("Another choice came after this one.")]
    Superseded,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub(crate) enum ReplaceError {
    #[error("a plan that replaces installed packages can't also build from the AUR")]
    WithBuilds,
    #[error("a plan that replaces installed packages can't also end holds")]
    EndingHolds,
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

impl ChoiceError {
    #[must_use]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            ChoiceError::PlanGone => "not_found",
            ChoiceError::Superseded => "canceled",
            ChoiceError::Unreadable
            | ChoiceError::NotUpdateAll
            | ChoiceError::StillChecking
            | ChoiceError::UnknownUpdate(_)
            | ChoiceError::NeedsAnother { .. } => "bad_request",
        }
    }
}

impl PlanError {
    pub(super) fn explained(self, change: &Change, dbs: &PackageDbs) -> PlanError {
        match self {
            PlanError::Pacman(PrintError::Breaks(needs)) => blockers::explained(needs, change, dbs),
            other => other,
        }
    }

    #[must_use]
    pub(crate) fn code(&self) -> &'static str {
        match self {
            PlanError::Sync(SyncError::Offline)
            | PlanError::Aur(AurPlanError::Rpc(RpcError::Offline(_)))
            | PlanError::Vaur(VerificationError::Unavailable) => "unreachable",
            PlanError::Vaur(_) => "vaur_mismatch",
            PlanError::Sync(_) | PlanError::Aur(AurPlanError::Pin(PinError::Clone { .. })) => {
                "download_failed"
            }
            PlanError::Pacman(PrintError::Refused(_) | PrintError::Breaks(_))
            | PlanError::Blocked(_) => "pacman_failed",
            PlanError::Aur(AurPlanError::NotInAur(_) | AurPlanError::Unresolvable { .. }) => {
                "not_found"
            }
            PlanError::Replace(_) => "cant_replace",
            PlanError::Choice(error) => error.code(),
            PlanError::Pacman(_)
            | PlanError::Dbs(_)
            | PlanError::Without(_)
            | PlanError::Space(_)
            | PlanError::Aur(_) => "failed",
        }
    }

    #[must_use]
    pub(crate) fn message(&self) -> String {
        match self {
            PlanError::Vaur(error) => error.to_string(),
            PlanError::Sync(SyncError::Offline) => {
                "Couldn't reach the package servers. Check your internet connection, then try again."
                    .to_string()
            }
            PlanError::Aur(AurPlanError::Rpc(RpcError::Offline(_))) => aur::UNREACHED.to_string(),
            PlanError::Aur(AurPlanError::Pin(PinError::NoGit)) => PinError::NoGit.to_string(),
            PlanError::Pacman(PrintError::Refused(said)) => {
                format!("Couldn't work out the changes: {said}")
            }
            PlanError::Pacman(PrintError::Breaks(needs)) => needs.to_string(),
            PlanError::Blocked(blocked) => blocked.to_string(),
            PlanError::Choice(error) => error.to_string(),
            other => format!("Couldn't work out the changes: {other}"),
        }
    }
}
