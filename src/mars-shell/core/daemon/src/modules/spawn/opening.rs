use std::path::{Path, PathBuf};

use super::request::{Program, Request, Started};
use super::starting::start_all;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::modules::handlers::{self, AppOpening, Fallback, Opening};
use crate::util;
use crate::util::file_manager::{self, ShowError};
use crate::util::xdg;

const XDG_OPEN: &str = "xdg-open";
const OLD_SHIMS: &str = ".local/share/mars/shims";
pub(super) const SHIM_GUARD: &str = "MARS_XDG_OPEN_GUARD";

pub(super) async fn open(
    hub: &Hub,
    uri: String,
    token: Option<String>,
    offer: bool,
) -> Result<(), CmdError> {
    let opening = tokio::task::spawn_blocking(move || handlers::default_opening(&uri))
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))??;
    let program = match opening {
        Opening::App(opening) => app_program(opening),
        Opening::ShowInFolder {
            file,
            opened_as,
            folder,
            offer: suggested,
        } => {
            if offer
                && let Some(suggested) = suggested
                && handlers::raise_install_offer(hub, &suggested, Fallback::ShowInFolder)
            {
                return Ok(());
            }
            let shown_by = file_manager::bus_name(hub.profile());
            match file_manager::show_item(shown_by, Path::new(&file), token.as_deref()).await {
                Ok(()) => return Ok(()),
                Err(ShowError::Failed(error)) => return Err(CmdError::from(&error)),
                Err(ShowError::NoFileManager) => {
                    app_program(folder.ok_or_else(|| handlers::no_app_or_file_manager(&opened_as))?)
                }
            }
        }
        Opening::UnhandledLink(link) => link_program(link, real_xdg_open)?,
    };
    let request = Request {
        program,
        cwd: None,
        token,
        from: None,
        place: None,
    };
    start_all(hub, request).await
}

fn real_xdg_open() -> Option<PathBuf> {
    util::which_outside(
        XDG_OPEN,
        &[mars_prefix::shims(), xdg::home().join(OLD_SHIMS)],
    )
}

pub(super) fn app_program(AppOpening { app, argument }: AppOpening) -> Program {
    Program::Entry {
        id: app,
        action: None,
        parameter: None,
        files: vec![argument],
    }
}

pub(super) fn link_program(
    link: String,
    xdg_open: impl FnOnce() -> Option<PathBuf>,
) -> Result<Program, CmdError> {
    let xdg_open = xdg_open()
        .ok_or_else(|| CmdError::new("failed", format!("{XDG_OPEN}: No such file or directory")))?;
    Ok(Program::Command {
        argv: vec![xdg_open.to_string_lossy().into_owned(), link],
        started: Started::PastShims,
    })
}
