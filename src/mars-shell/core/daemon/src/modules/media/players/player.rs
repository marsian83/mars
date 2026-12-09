use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Playing,
    Paused,
    Stopped,
}

impl From<&str> for Status {
    fn from(name: &str) -> Status {
        match name {
            "Playing" => Status::Playing,
            "Paused" => Status::Paused,
            _ => Status::Stopped,
        }
    }
}

impl Status {
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Status::Playing => "Playing",
            Status::Paused => "Paused",
            Status::Stopped => "Stopped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrival {
    AtStart,
    WhileRunning,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reading {
    Estimate,
    Asked(Option<f64>),
    Seeked(f64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "MPRIS's five independent Can* properties"
)]
pub(crate) struct Can {
    pub play: bool,
    pub pause: bool,
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Player {
    pub instance: String,
    pub status: Status,
    pub meta: Map<String, Value>,
    pub can: Can,
}
