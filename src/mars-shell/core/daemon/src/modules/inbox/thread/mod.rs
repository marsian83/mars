mod about;
mod albums;
mod away;
mod calls;
mod fetching;
#[cfg(test)]
mod goldens;
mod lifecycle;
mod messages;
mod msg;
mod outgoing;
mod placing;
mod replies;
mod rows;
mod sending;
mod unsent;

use std::collections::{HashMap, HashSet};

use jiff::tz::TimeZone;

use about::About;
use away::{Away, Unsettled};
use fetching::AskedFetch;
use sending::Expected;

pub(super) use calls::{Call, PageKind};
pub(super) use fetching::{FetchFor, Fetched};
pub(super) use msg::Msg;
pub(super) use outgoing::{Outgoing, Words, file_kind};

pub(super) const PAGE: u32 = 40;

#[derive(Clone, Debug)]
struct Bubble {
    msg: Msg,
    shown: Msg,
    run: bool,
    album_head: Option<String>,
    album_members: Option<Vec<String>>,
    made: u64,
    shown_first_as: Option<String>,
    own_files: Msg,
}

#[derive(Clone, Debug, PartialEq)]
enum Item {
    Day { n: u64, ts: i64 },
    Unread { count: usize },
    Msg(String),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Viewer {
    pub attended: bool,
    pub at_bottom: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pin {
    pub id: String,
    pub line: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paging {
    Settled,
    Loading,
    OlderFailed,
}

#[derive(Clone, Debug)]
pub(super) struct Thread {
    pub chat: Msg,
    pub parent: String,
    head: Option<Bubble>,
    pub account: String,
    pub tz: TimeZone,
    pub serial: u64,
    items: Vec<Item>,
    bubbles: HashMap<String, Bubble>,
    first: Option<Msg>,
    last: Option<Msg>,
    pub more: bool,
    paging: Paging,
    pub asked_phone: bool,
    to_fetch: Vec<String>,
    fetching: usize,
    unfetchable: HashSet<String>,
    pub about: About,
    pub pins: Vec<Pin>,
    pub viewer: Viewer,
    pub calls: Vec<Call>,
    days: u64,
    mades: u64,
    expected: Vec<Expected>,
    unsettled: Vec<Unsettled>,
    away: Away,
    sent_count: u64,
    asked_fetches: HashMap<String, AskedFetch>,
}
