use serde_json::json;

use crate::hub::Hub;
use crate::mailbox::Cmd;
use crate::util::file_chooser::{self, Ask, AskingApp, Filter};
use crate::util::xdg;

const KEY: &str = "wallpaper";
const TITLE: &str = "Wallpaper";
const FILTER: &str = "Pictures";
const GLOBS: [&str; 3] = ["*.jpg", "*.jpeg", "*.png"];
const PICTURES_DIR: &str = "PICTURES";

pub(super) async fn answer(hub: Hub, cmd: Cmd) {
    let pictures = xdg::user_dir_named(PICTURES_DIR);
    let ask = Ask {
        app: AskingApp::settings(),
        key: KEY,
        title: TITLE,
        filter: Some(Filter::of_globs(FILTER, &GLOBS)),
        multiple: false,
        folder: pictures.as_deref(),
    };
    let chosen = file_chooser::files_chosen(&hub, &ask).await;
    cmd.reply
        .send(chosen.map(|chosen| json!({"path": chosen.first()})));
}
