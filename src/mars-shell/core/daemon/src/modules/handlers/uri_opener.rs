use std::path::Path;

use serde_json::json;

use super::commands::Read;
use super::offer::{Offer, offer_for};
use super::opening::{NO_APP, type_of};
use crate::mailbox::CmdError;
use crate::modules::files::mime;
use crate::util::file_uri;

const SCHEME_HANDLER: &str = "x-scheme-handler/";
const FILE_SCHEME: &str = "file";
const SCHEME_END: char = ':';
const SCHEME_MARKS: [char; 3] = ['+', '-', '.'];

#[derive(Debug, PartialEq, Eq)]
pub struct AppOpening {
    pub app: String,
    pub argument: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Opening {
    App(AppOpening),
    ShowInFolder {
        file: String,
        opened_as: String,
        folder: Option<AppOpening>,
        offer: Option<Offer>,
    },
    UnhandledLink(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Opened {
    File(String),
    Link { scheme: String, uri: String },
    Unknown,
}

impl Opened {
    #[must_use]
    pub(super) fn of(uri: &str) -> Opened {
        if uri.starts_with('/') {
            return Opened::File(uri.to_string());
        }
        if let Some(path) = file_uri::uri_path(uri) {
            return Opened::File(path);
        }
        match scheme_of(uri).map(str::to_ascii_lowercase) {
            Some(scheme) if scheme != FILE_SCHEME => Opened::Link {
                scheme,
                uri: uri.to_string(),
            },
            _ => Opened::Unknown,
        }
    }
}

fn scheme_of(uri: &str) -> Option<&str> {
    let (scheme, _) = uri.split_once(SCHEME_END)?;
    let mut characters = scheme.chars();
    let starts_with_letter = characters.next()?.is_ascii_alphabetic();
    let rest_allowed = characters.all(|c| c.is_ascii_alphanumeric() || SCHEME_MARKS.contains(&c));
    (starts_with_letter && rest_allowed).then_some(scheme)
}

pub(super) fn default_opening(read: &Read, uri: &str) -> Result<Opening, CmdError> {
    match Opened::of(uri) {
        Opened::File(path) => file_opening(read, path),
        Opened::Link { scheme, uri } => {
            let handler = format!("{SCHEME_HANDLER}{scheme}");
            Ok(match default_app(read, &handler) {
                Some(app) => Opening::App(AppOpening { app, argument: uri }),
                None => Opening::UnhandledLink(uri),
            })
        }
        Opened::Unknown => Err(CmdError::bad_request(format!(
            "{uri} is neither an absolute path nor a link"
        ))),
    }
}

fn file_opening(read: &Read, path: String) -> Result<Opening, CmdError> {
    let (opened_as, choices) = read.opening_choices(type_of(&read.types, &path)?);
    if let Some(app) = choices.default {
        return Ok(Opening::App(AppOpening {
            app,
            argument: path,
        }));
    }
    let nothing_opens = || no_app(&opened_as, format!("no app opens {opened_as}"));
    if opened_as == mime::FOLDER {
        return Err(nothing_opens());
    }
    let offer = offer_for(&read.types, &path, &opened_as);
    let folder = Path::new(&path).parent().ok_or_else(nothing_opens)?;
    let folder = default_app(read, mime::FOLDER).map(|app| AppOpening {
        app,
        argument: folder.to_string_lossy().into_owned(),
    });
    Ok(Opening::ShowInFolder {
        file: path,
        opened_as,
        folder,
        offer,
    })
}

#[must_use]
pub fn no_app_or_file_manager(opened_as: &str) -> CmdError {
    let message = format!("no app opens {opened_as}, and no file manager shows its folder");
    no_app(opened_as, message)
}

fn no_app(opened_as: &str, message: String) -> CmdError {
    CmdError::new(NO_APP, message).with_detail(json!({"mimes": [opened_as]}))
}

fn default_app(read: &Read, mime: &str) -> Option<String> {
    read.opening_choices(mime).1.default
}
