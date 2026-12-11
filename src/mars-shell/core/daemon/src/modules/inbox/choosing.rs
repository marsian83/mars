use std::path::PathBuf;

use serde_json::{Value, json};

use super::Reader;
use super::commands::arg;
use crate::mailbox::Cmd;
use crate::util::file_chooser::{self, Ask, AskingApp, Filter};

const ATTACH_KEY: &str = "inbox.attach";
const ATTACH_TITLE: &str = "Send a photo or a file";
const STATUS_KEY: &str = "inbox.status";
const STATUS_TITLE: &str = "A photo or a video for your Status";
const STATUS_FILTER: &str = "Photos and videos";
const STATUS_MEDIA: [&str; 3] = ["image/jpeg", "image/png", "video/mp4"];

fn ask_for(purpose: &str) -> Ask<'static> {
    let app = AskingApp::inbox();
    if purpose == "status" {
        return Ask {
            app,
            key: STATUS_KEY,
            title: STATUS_TITLE,
            filter: Some(Filter::of_mime_types(STATUS_FILTER, &STATUS_MEDIA)),
            multiple: false,
            folder: None,
        };
    }
    Ask {
        app,
        key: ATTACH_KEY,
        title: ATTACH_TITLE,
        filter: None,
        multiple: false,
        folder: None,
    }
}

fn answer(chosen: &[PathBuf]) -> Value {
    let path = chosen
        .first()
        .map(|path| path.to_string_lossy().into_owned());
    json!({"path": path.unwrap_or_default()})
}

impl Reader {
    pub(super) fn choose_file(&self, cmd: Cmd) {
        let ask = ask_for(&arg(&cmd, "purpose"));
        let hub = self.ctx.hub.clone();
        self.ctx.spawn(async move {
            let chosen = file_chooser::files_chosen(&hub, &ask).await;
            cmd.reply.send(chosen.map(|chosen| answer(&chosen)));
        });
    }
}
