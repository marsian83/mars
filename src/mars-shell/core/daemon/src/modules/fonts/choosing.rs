use std::path::PathBuf;

use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::util::file_chooser::{self, Ask, AskingApp, Filter};
use crate::util::xdg;

const KEY: &str = "fonts";
const TITLE: &str = "Font";
const FILTER: &str = "Fonts";
const GLOBS: [&str; 2] = ["*.ttf", "*.otf"];
const DOWNLOADS_DIR: &str = "DOWNLOAD";

pub(super) async fn file_chosen(hub: Hub) -> Result<Option<PathBuf>, CmdError> {
    let downloads = xdg::user_dir_named(DOWNLOADS_DIR);
    let ask = Ask {
        app: AskingApp::settings(),
        key: KEY,
        title: TITLE,
        filter: Some(Filter::of_globs(FILTER, &GLOBS)),
        multiple: false,
        folder: downloads.as_deref(),
    };
    let chosen = file_chooser::files_chosen(&hub, &ask).await?;
    Ok(chosen.into_iter().next())
}
