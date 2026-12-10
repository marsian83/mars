use std::path::{Path, PathBuf};

use super::planning::{TERMINAL, TERMINAL_RUNS};
use super::request::{Launch, Program, Request, ScopeFor, Started};
use crate::mailbox::CmdError;
use crate::util::app_scope::{self, APP_SLICE, Intent};
use crate::util::desktop::{AppIndex, Entry, StartError};

const NEW_WINDOW_ACTION_START: &str = "new-";
const NEW_WINDOW_ACTION_END: &str = "window";

pub(super) fn launches(request: Request, apps: &AppIndex) -> Result<Vec<Launch>, CmdError> {
    let Request {
        program,
        cwd,
        token,
        ..
    } = request;
    let (argv, scope, past_shims) = match program {
        Program::Command { argv, started } => {
            let past_shims = started == Started::PastShims;
            let scope = match started {
                Started::AsItIs => None,
                Started::InScope { slice } => Some(command_scope(&argv[0], slice)),
                Started::PastShims => Some(command_scope(&argv[0], APP_SLICE.to_string())),
            };
            (argv, scope, past_shims)
        }
        Program::Terminal { argv, chosen } => {
            let scope = terminal_scope(chosen.as_deref(), &argv[0], apps);
            (argv, Some(scope), false)
        }
        Program::Entry {
            id, action, files, ..
        } => {
            let entry = apps
                .entry(&id)
                .ok_or_else(|| CmdError::not_found(format!("no app {id}")))?;
            return entry_launches(entry, action.as_deref(), &files, cwd, token.as_deref());
        }
    };
    Ok(vec![Launch {
        argv,
        cwd,
        token,
        scope,
        intent: None,
        past_shims,
    }])
}

fn entry_launches(
    entry: &Entry,
    action: Option<&str>,
    files: &[String],
    cwd: Option<PathBuf>,
    token: Option<&str>,
) -> Result<Vec<Launch>, CmdError> {
    let lines = entry
        .command_lines(action, files)
        .map_err(|error| match error {
            StartError::NoAction { .. } => CmdError::not_found(error.to_string()),
            StartError::Exec { .. } => CmdError::new("failed", error.to_string()),
        })?;
    let scope = entry_scope(entry);
    let intent = intent_of_action(action);
    let cwd = entry.working_dir.clone().or(cwd);
    Ok(lines
        .into_iter()
        .map(|line| Launch {
            argv: if entry.terminal {
                [TERMINAL.to_string(), TERMINAL_RUNS.to_string()]
                    .into_iter()
                    .chain(line)
                    .collect()
            } else {
                line
            },
            cwd: cwd.clone(),
            token: token.map(str::to_string),
            scope: Some(scope.clone()),
            intent,
            past_shims: false,
        })
        .collect())
}

pub(super) fn terminal_scope(chosen: Option<&str>, program: &str, apps: &AppIndex) -> ScopeFor {
    chosen.and_then(|id| apps.entry(id)).map_or_else(
        || command_scope(program, APP_SLICE.to_string()),
        entry_scope,
    )
}

pub(super) fn intent_of_action(action: Option<&str>) -> Option<Intent> {
    action
        .is_some_and(opens_a_new_window)
        .then_some(Intent::NewWindow)
}

fn opens_a_new_window(action: &str) -> bool {
    action
        .strip_prefix(NEW_WINDOW_ACTION_START)
        .is_some_and(|rest| rest.ends_with(NEW_WINDOW_ACTION_END))
}

#[must_use]
pub fn new_window_action(entry: &Entry) -> Option<&str> {
    entry
        .actions
        .iter()
        .map(|action| action.id.as_str())
        .find(|action| opens_a_new_window(action))
}

pub(super) fn entry_scope(entry: &Entry) -> ScopeFor {
    ScopeFor {
        app: app_scope::app_of_entry(&entry.id).to_string(),
        slice: APP_SLICE.to_string(),
        description: entry.description(),
        source_path: Some(entry.file.clone()),
    }
}

pub(super) fn command_scope(program: &str, slice: String) -> ScopeFor {
    let name = Path::new(program).file_name().map_or_else(
        || program.to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    ScopeFor {
        app: name.clone(),
        slice,
        description: name,
        source_path: None,
    }
}
