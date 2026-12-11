use serde::{Deserialize, Serialize};

use crate::modules::drives::uri_path::absolute_path;
use crate::modules::settings::window_process;

const PLACE_SCHEMES: [&str; 2] = ["trash:", "phone://"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Request {
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub properties: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_open_window: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Front {
    Open(Request),
    Toggle,
    Close,
}

impl window_process::Requested for Request {
    fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }
}

impl Request {
    #[must_use]
    pub(super) fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.items.is_empty() && self.properties.is_empty()
    }

    #[must_use]
    pub(super) fn cleaned(self) -> Request {
        Request {
            folders: kept(self.folders, location),
            items: kept(self.items, absolute_path),
            properties: kept(self.properties, absolute_path),
            token: self.token.filter(|token| !token.is_empty()),
            in_open_window: self.in_open_window,
        }
    }
}

fn kept(asked: Vec<String>, keep: fn(&str) -> Option<String>) -> Vec<String> {
    asked
        .into_iter()
        .filter_map(|text| {
            let found = keep(&text);
            if found.is_none() {
                log::info!("explorer: {text:?} is not an absolute path or a place: dropped");
            }
            found
        })
        .collect()
}

#[must_use]
pub(super) fn location(text: &str) -> Option<String> {
    if PLACE_SCHEMES.iter().any(|scheme| text.starts_with(scheme)) {
        return Some(text.to_string());
    }
    absolute_path(text)
}

#[must_use]
pub(super) fn front(words: &[&str]) -> Option<Front> {
    let (verb, rest) = words.split_first()?;
    match *verb {
        "open" => Some(Front::Open(opened(rest).cleaned())),
        "toggle" => Some(Front::Toggle),
        "close" => Some(Front::Close),
        _ => None,
    }
}

fn opened(words: &[&str]) -> Request {
    let mut request = Request::default();
    let mut selecting = false;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match *word {
            "--select" => selecting = true,
            "--token" => request.token = words.next().map(ToString::to_string),
            word if selecting => request.items.push(word.to_string()),
            word => request.folders.push(word.to_string()),
        }
    }
    request
}
