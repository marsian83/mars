use zbus::zvariant::{SerializeDict, Type};

/// Who got one of our messages: (id, name, delivered, read, played; s, 0 not yet).
pub type Receipt = (String, String, i64, i64, i64);
/// The oldest message we hold of a chat: (id, from me, time).
pub type Oldest = (String, bool, i64);

/// One chat as the shell lists it.
#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
pub struct Chat {
    pub id: String,
    pub name: String,
    pub group: bool,
    pub unread: u32,
    /// Time of the last message (s).
    pub ts: i64,
    /// The last message, as one short line ("You: on my way").
    pub last: String,
    pub muted: bool,
    pub archived: bool,
    /// A file, or empty. The service fills it in.
    pub picture: String,
    /// The name they gave themselves ("~ Alice"), where the title is something else (their
    /// number): what WhatsApp shows beside it. Empty otherwise.
    pub about: String,
    /// Kept at the top of the list.
    pub pinned: bool,
    /// Marked unread by hand (shown as a dot, where there is no count).
    pub marked: bool,
    /// Something unread there names you, or answers you: shown as "@", and counted even
    /// while the chat is muted.
    pub mentioned: bool,
    /// Disappearing messages: they go after this long (s); 0 when they stay.
    pub expiration: u32,
    /// Someone who isn't among your contacts (or a bot), a mail thread outside Primary:
    /// shown, never counted, never "for you".
    pub stranger: bool,
    /// What kind of chat, where the service tells more than person or group: "group",
    /// "channel" (posts), "forum" (topics), "bot", "mail" (a thread); Slack's "channel",
    /// "private", "dm", "group-dm", and the chats listing messages kept elsewhere: "threads"
    /// (`~threads`), "activity" (`~activity`); empty for a person or a plain chat.
    pub kind: String,
    /// You can't write here (a channel of someone else's): the shell shows no field.
    pub readonly: bool,
    /// A mail thread's own labels (the account's, not the system's), by name, sorted.
    pub labels: Vec<String>,
    /// The text of a mail thread's unsent answer, saved as a draft; empty for none.
    pub draft: String,
    /// The one person a one-to-one chat is with, where that isn't the chat's own id (a
    /// Slack DM's user); "" otherwise.
    pub person: String,
    /// A shared channel's or an outside person's company; "" for your own.
    pub org: String,
    /// How many people are in a channel; 0 when not told.
    pub members: u32,
    /// A group that counts (and notifies) every message, not only those naming you: a
    /// Slack chat set to every message, a group DM.
    pub loud: bool,
    /// The availability of a one-to-one chat's `person` (as `bus::Availability` has it):
    /// "active", "away" or ""; notifications paused; in a huddle; their custom status. The
    /// service fills these in.
    pub presence: String,
    pub paused: bool,
    pub huddling: bool,
    pub status_emoji: String,
    pub status_emoji_file: String,
    pub status_text: String,
    pub status_until: i64,
    /// A huddle is going on in the chat.
    pub huddle: bool,
    /// A mail in the thread came with attachments. The service fills it in.
    pub attached: bool,
    /// Replies you follow in this chat that you haven't read (Slack's threads), the newest
    /// one's time (s; 0 for none), it as one line ("Alice: on it"), and the message whose
    /// replies it is among. The service fills these in.
    pub replies_unread: u32,
    pub replies_ts: i64,
    pub replies_line: String,
    pub replies_parent: String,
}

/// What the Inbox shows of a chat when asked (the service fills it in).
#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
pub struct ChatInfo {
    pub id: String,
    pub name: String,
    pub group: bool,
    /// A person's "about" line; a group's description.
    pub about: String,
    /// A person's number (+...), where known.
    pub number: String,
    /// Their picture, full size (a file), or empty.
    pub picture: String,
    pub business: bool,
    pub blocked: bool,
    /// Disappearing messages: they go after this long (s); 0 when they stay.
    pub expiration: u32,
    /// A group: when it was made (s) and by whom, its members as (id, name, role: "member",
    /// "admin", "owner"; you are among them as "you ..."; their picture as a file, where
    /// one is kept), whether you are an admin, whether only admins may send, or change its
    /// settings.
    pub created: i64,
    pub creator: String,
    pub members: Vec<(String, String, String, String)>,
    pub admin: bool,
    pub announce: bool,
    pub locked: bool,
}

/// One message as the shell shows it.
#[derive(Debug, Clone, Default, PartialEq, SerializeDict, Type)]
#[zvariant(signature = "a{sv}")]
pub struct Shown {
    pub id: String,
    pub sender: String,
    /// The sender as we know them: address book, else what they call themselves.
    pub name: String,
    pub me: bool,
    pub ts: i64,
    pub kind: String,
    pub text: String,
    /// The message this one answers, as one line, kept with it (it stays when that one is
    /// deleted or isn't here); empty for none.
    pub quoted: String,
    /// That message's id in this chat, so the shell can go to it; empty when it is
    /// elsewhere (a Status) or unknown.
    pub quoted_id: String,
    /// Photos and videos sent together share this (the service's id for the batch); the
    /// shell draws a run of them from one sender as one grid. Empty for none.
    pub album: String,
    pub status: u32,
    /// The picture or file once fetched, else empty.
    pub media: String,
    /// What people answered it with: "👍 2 ❤️", the most first; empty for none.
    pub reactions: String,
    /// Its sender changed it after sending.
    pub edited: bool,
    /// A photo's, a video's, a sticker's size (px) as sent, so its place is the right
    /// shape before it is here; 0 when unknown. The service fills these in.
    pub width: u32,
    pub height: u32,
    /// A small blurry preview that came with it (a file), to show until it is fetched.
    pub thumb: String,
    /// How long a video or a voice message lasts (s), and how big its file is (bytes); 0
    /// when unknown. A video sent as a GIF (silent, looping) is `gif`; a sticker that moves
    /// is `animated`. The service fills these in.
    pub seconds: u32,
    pub size: u64,
    /// A fetched video's first frame, sharp (a file); empty until then.
    pub poster: String,
    /// It can play while it is fetched (it came with what checks it as it comes).
    pub streams: bool,
    pub gif: bool,
    pub animated: bool,
    /// The people its text names, as they now read in it ("@Alice"; "@all" for everyone in
    /// a group), to be set apart; and in the same order, whom each means (a person's or a
    /// group's id; empty for everyone).
    pub mentions: Vec<String>,
    pub mention_ids: Vec<String>,
    /// It names you (or everyone, in a group).
    pub for_you: bool,
    /// You starred it (here or on the phone).
    pub starred: bool,
    /// What it shows besides its text, the service fills these in. A link's preview: its
    /// address, title and description (`thumb` its picture). A place: its name and address
    /// as title and description, `url` where it opens, and where it is. A document: its
    /// file name as title, `mime`, `pages`. A contact: its name as title, and each of the
    /// people it holds as "name\tnumber\twhatsapp id" (the id empty where they have none).
    pub url: String,
    pub title: String,
    pub description: String,
    pub latitude: f64,
    pub longitude: f64,
    pub mime: String,
    pub pages: u32,
    pub people: Vec<String>,
    /// A poll (its question is `title`): its options, how many chose each, which you chose,
    /// and who chose each (the newest first, as name and picture file, the picture empty
    /// where none is kept); how many one may choose (0: any number).
    pub options: Vec<String>,
    pub votes: Vec<u32>,
    pub chosen: Vec<bool>,
    pub voters: Vec<Vec<(String, String)>>,
    pub selectable: u32,
    /// A text Status post's background ("#rrggbb"; empty for none) and its typeface (WhatsApp's
    /// numbering: 0 plain, 1 serif, 2 script, ...).
    pub background: String,
    pub font: u32,
    /// The forum topic it's in (1: General); 0 outside forums.
    pub topic: u32,
    /// A bot's buttons under it, in rows of (label, address): the address only for a button
    /// that opens a link; the others are pressed (`Press`). The service fills these in.
    pub buttons: Vec<Vec<(String, String)>>,
    /// How many have seen it (a channel's post); 0 when not told.
    pub views: u32,
    /// The emoji you answered it with ("" for none): one of `reactions`, yours.
    pub reacted: String,
    /// A mail's HTML, cleaned down to what the shell's rich text draws ("" for a plain
    /// mail); whom it went to and who had a copy ("Name <address>"); its attachments as
    /// (file name, type, bytes), counted from 0 for `Attachment`. The service fills these in.
    pub html: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub attachments: Vec<(String, String, u64)>,
    /// The history a mail quotes, cut from below its own words: as text, and as cleaned
    /// HTML ("" for a plain mail). Both "" when nothing was cut.
    pub quote: String,
    pub quote_html: String,
    /// The message whose replies this one is among ("" for a chat's own message), and
    /// whether it was sent to the chat too.
    pub parent: String,
    pub in_chat: bool,
    /// The replies under it: how many (0: none), who answered as (name, picture file; the
    /// newest first, at most 5), when the last came (s), whether you follow them and how
    /// many of them you haven't read.
    pub replies: u32,
    pub repliers: Vec<(String, String)>,
    pub last_reply: i64,
    pub following: bool,
    pub unread_replies: u32,
    /// A message listed outside its own chat (Threads, Activity): the chat it is in, and
    /// that chat's name. Both "" in its own chat.
    pub origin: String,
    pub origin_name: String,
    /// Every emoji you answered it with, where a service lets you add several (`reacted`
    /// stays the first of them). The service fills it in.
    pub yours: Vec<String>,
    /// Custom emoji it uses, in its text and its reactions: (":name:", picture file).
    pub emoji: Vec<(String, String)>,
    /// Named links: (the words shown in `text`, the address).
    pub links: Vec<(String, String)>,
    /// On an Activity row, what happened: "mention", "reaction", "reply", "invite".
    pub activity: String,
    /// The sender's custom status emoji: a character, or ":name:" (its picture in `emoji`).
    pub sender_emoji: String,
    /// The sender's company, when it isn't yours (Slack Connect); "" otherwise.
    pub org: String,
    /// A scheduled message (listed in `~scheduled`): when it goes (s); 0 otherwise.
    pub scheduled: i64,
    /// An audio or video clip (its `seconds`, `media` as a voice message's), and the words
    /// the service heard in it ("" for none).
    pub clip: bool,
    pub transcript: String,
}

/// What the store keeps of a message's replies: how many, the last one's time (s), who
/// answered (ids, the newest first, at most 5), whether you follow them, how many you
/// haven't read and whether one of those names you, and the service's own mark of how far
/// you read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Replies {
    pub count: u32,
    pub last_ts: i64,
    pub repliers: Vec<String>,
    pub following: bool,
    pub unread: u32,
    pub mentioned: bool,
    pub read_ts: String,
}

/// How far one of our own messages has got.
/// Where Status posts are kept (theirs and ours): as messages, but in no chat of the list.
pub const STATUS_CHAT: &str = "status@broadcast";

pub mod status {
    #[allow(dead_code)] // what the shell shows before a send returns
    pub const SENDING: u32 = 0;
    pub const SENT: u32 = 1;
    pub const DELIVERED: u32 = 2;
    pub const READ: u32 = 3;
    /// (a receipt, never a message's status: a voice message of ours was played)
    pub const PLAYED: u32 = 4;
    pub const FAILED: u32 = 9;
}

pub struct Message<'a> {
    pub chat: &'a str,
    pub id: &'a str,
    pub sender: &'a str,
    pub sender_name: &'a str,
    pub from_me: bool,
    pub ts: i64,
    /// "text", "image", "video", "voice", "audio", "document", "sticker", "location",
    /// "contact", "poll", "call"; "notice" for a line about the chat (a setting changed),
    /// which never counts as unread.
    pub kind: &'a str,
    pub text: &'a str,
    pub quoted: &'a str,
    pub quoted_id: &'a str,
    pub status: u32,
    /// The service's own encoding of the message, kept for media that can be fetched later.
    pub raw: Option<&'a [u8]>,
}
