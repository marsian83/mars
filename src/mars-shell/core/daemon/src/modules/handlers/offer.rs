use serde_json::json;

use crate::hub::Hub;
use crate::modules::files::mime::{Kind, MimeDb};

const UI_SHOWN: &str = "ui.shown";
const PROMPTS: &str = "prompts";
const PROMPT_OWNER: &str = "handlers";
const PROMPT_KIND: &str = "open.install";

const LIBREOFFICE: Installable = Installable {
    id: "org.libreoffice.LibreOffice",
    name: "LibreOffice",
};
const FOLIATE: Installable = Installable {
    id: "com.github.johnfactotum.Foliate",
    name: "Foliate",
};

struct Installable {
    id: &'static str,
    name: &'static str,
}

const EPUB: &str = "application/epub+zip";
const FIXED_PAGES: [&str; 2] = ["application/oxps", "application/vnd.ms-xpsdocument"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub files: Vec<String>,
    pub mime: String,
    pub noun: &'static str,
    pub app: &'static str,
    pub app_name: &'static str,
}

#[must_use]
pub(super) fn offer_for(types: &MimeDb, file: &str, mime: &str) -> Option<Offer> {
    let mime = types.canonical(mime);
    let kind = types.document_kind(mime)?;
    let (app, noun) = match kind {
        _ if FIXED_PAGES.contains(&mime) => return None,
        _ if mime == EPUB => (FOLIATE, "e-books"),
        Kind::Spreadsheet => (LIBREOFFICE, "spreadsheets"),
        Kind::Slides => (LIBREOFFICE, "presentations"),
        _ => (LIBREOFFICE, "documents"),
    };
    Some(Offer {
        files: vec![file.to_string()],
        mime: mime.to_string(),
        noun,
        app: app.id,
        app_name: app.name,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    ShowInFolder,
    Nothing,
}

#[must_use]
pub fn raise(hub: &Hub, offer: &Offer, fallback: Fallback) -> bool {
    let ui_here = hub
        .get(UI_SHOWN)
        .is_some_and(|shown| shown["ui"].as_bool().unwrap_or_default());
    if !ui_here {
        return false;
    }
    let row = json!({
        "files": offer.files,
        "mime": offer.mime,
        "noun": offer.noun,
        "app": offer.app,
        "app_name": offer.app_name,
        "can_show": fallback == Fallback::ShowInFolder,
    });
    let earlier = hub.get(PROMPTS).unwrap_or_default();
    drop(hub.prompt_add(PROMPT_OWNER, PROMPT_KIND, &row));
    earlier
        .as_array()
        .into_iter()
        .flatten()
        .filter(|prompt| prompt["kind"] == PROMPT_KIND)
        .filter_map(|prompt| prompt["id"].as_str())
        .for_each(|id| hub.prompt_remove(id));
    true
}
