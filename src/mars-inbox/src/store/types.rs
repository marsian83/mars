use zbus::zvariant::{SerializeDict, Type};

pub(crate) type Receipt = (String, String, i64, i64, i64);
pub(super) type Oldest = (String, bool, i64);

#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a chat is a D-Bus dictionary of the shell's flags"
)]
pub(crate) struct Chat {
    pub id: String,
    pub name: String,
    pub group: bool,
    pub unread: u32,
    pub ts: i64,
    pub last: String,
    pub muted: bool,
    pub archived: bool,
    pub picture: String,
    pub about: String,
    pub pinned: bool,
    pub marked: bool,
    pub mentioned: bool,
    pub expiration: u32,
    pub stranger: bool,
    pub kind: String,
    pub readonly: bool,
    pub labels: Vec<String>,
    pub draft: String,
    pub person: String,
    pub org: String,
    pub members: u32,
    pub loud: bool,
    pub presence: String,
    pub paused: bool,
    pub huddling: bool,
    pub status_emoji: String,
    pub status_emoji_file: String,
    pub status_text: String,
    pub status_until: i64,
    pub huddle: bool,
    pub attached: bool,
    pub replies_unread: u32,
    pub replies_ts: i64,
    pub replies_line: String,
    pub replies_parent: String,
}

#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a chat's details are a D-Bus dictionary of the shell's flags"
)]
pub(crate) struct ChatInfo {
    pub id: String,
    pub name: String,
    pub group: bool,
    pub about: String,
    pub number: String,
    pub picture: String,
    pub business: bool,
    pub blocked: bool,
    pub expiration: Option<u32>,
    pub created: i64,
    pub creator: String,
    pub members: Vec<(String, String, String, String)>,
    pub admin: bool,
    pub announce: bool,
    pub locked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a message is a D-Bus dictionary of the shell's flags"
)]
pub(crate) struct Shown {
    pub id: String,
    pub sender: String,
    pub name: String,
    pub me: bool,
    pub ts: i64,
    pub kind: String,
    pub text: String,
    pub quoted: String,
    pub quoted_id: String,
    pub album: String,
    pub status: u32,
    pub media: String,
    pub reactions: String,
    pub edited: bool,
    pub width: u32,
    pub height: u32,
    pub thumb: String,
    pub seconds: u32,
    pub size: u64,
    pub poster: String,
    pub streams: bool,
    pub gif: bool,
    pub animated: bool,
    pub mentions: Vec<String>,
    pub mention_ids: Vec<String>,
    pub for_you: bool,
    pub starred: bool,
    pub url: String,
    pub title: String,
    pub description: String,
    pub latitude: f64,
    pub longitude: f64,
    pub mime: String,
    pub pages: u32,
    pub people: Vec<String>,
    pub options: Vec<String>,
    pub votes: Vec<u32>,
    pub chosen: Vec<bool>,
    pub voters: Vec<Vec<(String, String)>>,
    pub selectable: u32,
    pub background: String,
    pub font: u32,
    pub topic: u32,
    pub buttons: Vec<Vec<(String, String)>>,
    pub views: u32,
    pub reacted: String,
    pub html: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub attachments: Vec<(String, String, u64)>,
    pub quote: String,
    pub quote_html: String,
    pub parent: String,
    pub in_chat: bool,
    pub replies: u32,
    pub repliers: Vec<(String, String)>,
    pub last_reply: i64,
    pub following: bool,
    pub unread_replies: u32,
    pub origin: String,
    pub origin_name: String,
    pub yours: Vec<String>,
    pub emoji: Vec<(String, String)>,
    pub links: Vec<(String, String)>,
    pub activity: String,
    pub sender_emoji: String,
    pub org: String,
    pub scheduled: i64,
    pub clip: bool,
    pub transcript: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Replies {
    pub count: u32,
    pub last_ts: i64,
    pub repliers: Vec<String>,
    pub following: bool,
    pub unread: u32,
    pub mentioned: bool,
    pub read_ts: String,
}

pub(crate) const STATUS_CHAT: &str = "status@broadcast";

pub(crate) mod status {
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no service stores a message as still sending")
    )]
    pub(crate) const SENDING: u32 = 0;
    pub(crate) const SENT: u32 = 1;
    pub(crate) const DELIVERED: u32 = 2;
    pub(crate) const READ: u32 = 3;
    pub(crate) const PLAYED: u32 = 4;
    pub(crate) const FAILED: u32 = 9;
}

#[derive(Clone, Copy)]
pub(crate) struct Message<'a> {
    pub chat: &'a str,
    pub id: &'a str,
    pub sender: &'a str,
    pub sender_name: &'a str,
    pub from_me: bool,
    pub ts: i64,
    pub kind: &'a str,
    pub text: &'a str,
    pub quoted: &'a str,
    pub quoted_id: &'a str,
    pub status: u32,
    pub raw: Option<&'a [u8]>,
}
