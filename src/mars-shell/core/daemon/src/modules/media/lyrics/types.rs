use mars_fetch::http::HttpErr;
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

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FoundLyrics {
    pub lyrics: Option<Value>,
    pub cuts: Vec<Cut>,
}

pub(crate) struct Track<'a> {
    pub names: Names<'a>,
    pub length: f64,
}
