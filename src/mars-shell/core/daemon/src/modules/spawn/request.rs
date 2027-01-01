use std::path::PathBuf;

use crate::util::activatable_app::{ActivatableApp, Activation};
use crate::util::app_scope::{APP_SLICE, Intent};
use crate::util::icon_rect::IconRect;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Asked {
    Start(Request),
    Open {
        uri: String,
        token: Option<String>,
        offer: bool,
    },
    Adopt(Adoption),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Adoption {
    pub(super) pid: u32,
    pub(super) desktop_file: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Program {
    Command {
        argv: Vec<String>,
        started: Started,
    },
    Entry {
        id: String,
        action: Option<String>,
        parameter: Option<String>,
        files: Vec<String>,
    },
    Terminal {
        folder: Option<PathBuf>,
        command: Vec<String>,
        chosen: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Started {
    InScope { slice: String },
    PastShims,
    AsItIs,
}

impl Started {
    pub(super) fn as_app() -> Started {
        Started::InScope {
            slice: APP_SLICE.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Request {
    pub(super) program: Program,
    pub(super) cwd: Option<PathBuf>,
    pub(super) token: Option<String>,
    pub(super) from: Option<IconRect>,
    pub(super) place: Option<String>,
}

impl Request {
    pub(super) fn plain_app(&self) -> Option<&str> {
        match &self.program {
            Program::Entry {
                id,
                action: None,
                parameter: None,
                files,
            } if files.is_empty() => Some(id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ScopeFor {
    pub(super) app: String,
    pub(super) slice: String,
    pub(super) description: String,
    pub(super) source_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Launch {
    pub(super) argv: Vec<String>,
    pub(super) cwd: Option<PathBuf>,
    pub(super) token: Option<String>,
    pub(super) scope: Option<ScopeFor>,
    pub(super) intent: Option<Intent>,
    pub(super) past_shims: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct BusLaunch {
    pub(super) desktop_id: String,
    pub(super) app: ActivatableApp,
    pub(super) activation: Activation,
    pub(super) intent: Option<Intent>,
    pub(super) from: Option<IconRect>,
    pub(super) place: Option<String>,
}
