use serde::{Deserialize, Serialize};

use crate::modules::drives::uri_path::absolute_path;
use crate::modules::settings::window_process;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Request {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Front {
    Open(Request),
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
        self.paths.is_empty()
    }

    #[must_use]
    pub(super) fn cleaned(self) -> Request {
        Request {
            paths: self
                .paths
                .into_iter()
                .filter_map(|text| absolute(&text))
                .collect(),
            order: self.order.filter(|order| !order.is_empty()),
            token: self.token.filter(|token| !token.is_empty()),
        }
    }
}

fn absolute(text: &str) -> Option<String> {
    let found = absolute_path(text);
    if found.is_none() {
        log::info!("viewer: {text:?} is not an absolute path: dropped");
    }
    found
}

#[must_use]
pub(super) fn front(words: &[&str]) -> Option<Front> {
    let (verb, rest) = words.split_first()?;
    match *verb {
        "open" => Some(Front::Open(opened(rest).cleaned())),
        "close" => Some(Front::Close),
        _ => None,
    }
}

fn opened(words: &[&str]) -> Request {
    let mut request = Request::default();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match *word {
            "--token" => request.token = words.next().map(ToString::to_string),
            path => request.paths.push(path.to_string()),
        }
    }
    request
}
