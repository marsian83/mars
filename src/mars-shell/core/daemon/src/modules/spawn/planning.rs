use std::env;
use std::path::PathBuf;

use serde_json::Value;

use super::arguments::Args;
use super::request::{Adoption, Asked, Program, Request, Started};
use crate::mailbox::CmdError;
use crate::util::accounts;

pub(super) const TERMINAL: &str = "xdg-terminal-exec";
pub(super) const TERMINAL_RUNS: &str = "-e";
const TERMINAL_FOLDER: &str = "--dir=";
const SHELL_VARIABLE: &str = "SHELL";
pub(super) const SHELL_WITHOUT_ONE: &str = "/bin/sh";

pub(super) type ShellOf = fn() -> Option<String>;

pub(super) fn plan(verb: &str, args: &Value, shell: ShellOf) -> Result<Asked, CmdError> {
    let args = Args(args);
    let token = args.non_empty_text("token")?;
    let program = match verb {
        "spawn.cmd" => command_program(&args, shell)?,
        "spawn.open" => {
            let uri = args
                .non_empty_text("uri")?
                .ok_or_else(|| CmdError::bad_request("uri: a string".into()))?;
            let offer = !args.flag("without_offer")?;
            return Ok(Asked::Open { uri, token, offer });
        }
        "spawn.adopt" => {
            return Ok(Asked::Adopt(Adoption {
                pid: args.process_id("pid")?,
                desktop_file: args.absolute_path("desktop_file")?,
            }));
        }
        "spawn.app" => {
            let id = args
                .non_empty_text("desktop_id")?
                .ok_or_else(|| CmdError::bad_request("desktop_id: a string".into()))?;
            let action = args.non_empty_text("action")?;
            let parameter = args.text("parameter")?;
            if parameter.is_some() && action.is_none() {
                return Err(CmdError::bad_request(
                    "parameter: only with an action".into(),
                ));
            }
            Program::Entry {
                id,
                action,
                parameter,
                files: args.absolute_paths("files")?,
            }
        }
        other => return Err(CmdError::unknown(format!("no command {other}"))),
    };
    let cwd = match args.text("cwd")? {
        None => None,
        Some(cwd) => {
            let cwd = PathBuf::from(&cwd);
            if !cwd.is_absolute() {
                return Err(CmdError::bad_request("cwd: an absolute path".into()));
            }
            Some(cwd)
        }
    };
    Ok(Asked::Start(Request {
        program,
        cwd,
        token,
        from: args.icon_rect("from")?,
    }))
}

fn command_program(args: &Args<'_>, shell: ShellOf) -> Result<Program, CmdError> {
    let argv = args.strings("argv")?;
    let terminal = args.flag("terminal")?;
    if argv.is_empty() && !terminal {
        return Err(CmdError::bad_request("argv: empty".into()));
    }
    let folder = args.text("folder")?;
    if !terminal {
        if folder.is_some() {
            return Err(CmdError::bad_request("folder: only with terminal".into()));
        }
        let slice = args.non_empty_text("slice")?;
        let started = if args.flag("app")? {
            match slice {
                Some(slice) if slice.strip_suffix(".slice").is_some() && !slice.contains('/') => {
                    Started::InScope { slice }
                }
                Some(_) => return Err(CmdError::bad_request("slice: a name ending .slice".into())),
                None => Started::as_app(),
            }
        } else if slice.is_some() {
            return Err(CmdError::bad_request("slice: only with app".into()));
        } else {
            Started::AsItIs
        };
        return Ok(Program::Command { argv, started });
    }
    let mut in_terminal = vec![TERMINAL.to_string()];
    if let Some(folder) = &folder {
        if !folder.starts_with('/') {
            return Err(CmdError::bad_request("folder: an absolute path".into()));
        }
        in_terminal.push(format!("{TERMINAL_FOLDER}{folder}"));
    }
    let argv = if argv.is_empty() && folder.is_some() {
        vec![shell().unwrap_or_else(|| SHELL_WITHOUT_ONE.to_string())]
    } else {
        argv
    };
    if !argv.is_empty() {
        in_terminal.push(TERMINAL_RUNS.into());
    }
    in_terminal.extend(argv);
    Ok(Program::Terminal {
        argv: in_terminal,
        chosen: None,
    })
}

pub(super) fn users_shell() -> Option<String> {
    env::var(SHELL_VARIABLE)
        .ok()
        .filter(|shell| !shell.is_empty())
        .or_else(|| accounts::login_shell(rustix::process::getuid().as_raw()))
}
