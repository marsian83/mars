use mars_fetch::http::HttpErr;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::sponsor::Cut;
use super::super::text::Names;

#[derive(Debug)]
pub(super) struct Fail(pub String);

impl From<HttpErr> for Fail {
    fn from(e: HttpErr) -> Fail {
        Fail(format!("{e:?}"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Word {
    pub start: f64,
    pub duration: f64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TimedLine {
    pub start: f64,
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub at: f64,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Timing {
    Words,
    LinesOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum LyricsSource {
    Lrclib,
    NetEase,
}

impl LyricsSource {
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            LyricsSource::Lrclib => "LRCLIB",
            LyricsSource::NetEase => "NetEase",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Lyrics {
    pub rows: Value,
    pub source: LyricsSource,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FoundLyrics {
    pub lyrics: Option<Lyrics>,
    pub cuts: Vec<Cut>,
}

pub(crate) struct Track<'a> {
    pub names: Names<'a>,
    pub length: f64,
}
