//! Folders: the account's own groupings of chats ("Work", "Family"), made in Telegram. A
//! folder is rules (contacts, groups, channels, bots; leave out the muted, the read, the
//! archived) plus chats named in or out by hand, some of them pinned at its top. The rules
//! are fetched now and then and worked out against the chats the store holds, so a folder
//! follows its chats' unread counts and mutes as they change.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use grammers_client::Client;
use grammers_session::types::PeerId;
use grammers_tl_types as tl;

use super::Tg;
use super::sync::chat_id;
use crate::store::Chat;

/// How long fetched folders are taken as they are (they change only in another app).
const FRESH: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default)]
pub struct Folder {
    pub id: u32,
    pub title: String,
    contacts: bool,
    non_contacts: bool,
    groups: bool,
    channels: bool,
    bots: bool,
    no_muted: bool,
    no_read: bool,
    no_archived: bool,
    /// Pinned at its top, in this order (they're in it whatever the rules say).
    pinned: Vec<String>,
    include: HashSet<String>,
    exclude: HashSet<String>,
}

static FETCHED: Mutex<Option<(Instant, Vec<Folder>)>> = Mutex::new(None);

/// A chat named in a folder, as the store knows it ("" for one it can't be).
fn named(peer: &tl::enums::InputPeer, me: &str) -> String {
    use tl::enums::InputPeer as P;
    match peer {
        P::PeerSelf => me.to_string(),
        P::User(u) => PeerId::user(u.user_id).map(chat_id).unwrap_or_default(),
        P::Chat(c) => PeerId::chat(c.chat_id).map(chat_id).unwrap_or_default(),
        P::Channel(c) => PeerId::channel(c.channel_id)
            .map(chat_id)
            .unwrap_or_default(),
        P::UserFromMessage(u) => PeerId::user(u.user_id).map(chat_id).unwrap_or_default(),
        P::ChannelFromMessage(c) => PeerId::channel(c.channel_id)
            .map(chat_id)
            .unwrap_or_default(),
        P::Empty => String::new(),
    }
}

fn names(peers: &[tl::enums::InputPeer], me: &str) -> Vec<String> {
    peers
        .iter()
        .map(|p| named(p, me))
        .filter(|id| !id.is_empty())
        .collect()
}

fn title(text: &tl::enums::TextWithEntities) -> String {
    let tl::enums::TextWithEntities::Entities(t) = text;
    t.text.trim().to_string()
}

fn folder(raw: tl::enums::DialogFilter, me: &str) -> Option<Folder> {
    match raw {
        tl::enums::DialogFilter::Filter(f) => Some(Folder {
            id: u32::try_from(f.id).ok()?,
            title: title(&f.title),
            contacts: f.contacts,
            non_contacts: f.non_contacts,
            groups: f.groups,
            channels: f.broadcasts,
            bots: f.bots,
            no_muted: f.exclude_muted,
            no_read: f.exclude_read,
            no_archived: f.exclude_archived,
            include: names(&f.include_peers, me).into_iter().collect(),
            pinned: names(&f.pinned_peers, me),
            exclude: names(&f.exclude_peers, me).into_iter().collect(),
        }),
        // a folder shared by a link: only the chats it names
        tl::enums::DialogFilter::Chatlist(f) => Some(Folder {
            id: u32::try_from(f.id).ok()?,
            title: title(&f.title),
            include: names(&f.include_peers, me).into_iter().collect(),
            pinned: names(&f.pinned_peers, me),
            ..Folder::default()
        }),
        tl::enums::DialogFilter::Default => None, // ("All chats": the whole list already)
    }
}

impl Folder {
    /// Whether a chat is in it.
    pub fn holds(&self, chat: &Chat) -> bool {
        if self.pinned.contains(&chat.id) || self.include.contains(&chat.id) {
            return true;
        }
        if self.exclude.contains(&chat.id) {
            return false;
        }
        let kind = chat.kind.as_str();
        let by_rule = match kind {
            "bot" => self.bots,
            "channel" => self.channels,
            "group" | "forum" => self.groups,
            _ if chat.group => self.groups,
            _ if chat.stranger => self.non_contacts,
            _ => self.contacts,
        };
        by_rule
            && !(self.no_muted && chat.muted)
            && !(self.no_read && chat.unread == 0 && !chat.marked && !chat.mentioned)
            && !(self.no_archived && chat.archived)
    }

    /// Its chats out of these (newest first): the pinned ones at the top, in their order.
    pub fn chats(&self, all: Vec<Chat>) -> Vec<Chat> {
        let mut out: Vec<Chat> = all
            .into_iter()
            .filter(|c| self.holds(c))
            .map(|mut c| {
                c.pinned = self.pinned.contains(&c.id); // (a folder's own pins, not the list's)
                c
            })
            .collect();
        let at = |c: &Chat| {
            self.pinned
                .iter()
                .position(|p| *p == c.id)
                .unwrap_or(usize::MAX)
        };
        out.sort_by(|a, b| at(a).cmp(&at(b)).then(b.ts.cmp(&a.ts)));
        out
    }
}

/// The account's folders, in its order (fetched again after a minute).
pub async fn list(tg: &Tg, client: &Client) -> Result<Vec<Folder>> {
    if let Some((when, folders)) = &*FETCHED.lock().unwrap()
        && when.elapsed() < FRESH
    {
        return Ok(folders.clone());
    }
    let tl::enums::messages::DialogFilters::Filters(found) = client
        .invoke(&tl::functions::messages::GetDialogFilters {})
        .await?;
    let me = tg.me();
    let folders: Vec<Folder> = found
        .filters
        .into_iter()
        .filter_map(|f| folder(f, &me))
        .collect();
    *FETCHED.lock().unwrap() = Some((Instant::now(), folders.clone()));
    Ok(folders)
}

/// Fetched again next time (a folder changed in another app).
pub fn forget() {
    *FETCHED.lock().unwrap() = None;
}

/// How many of a folder's chats wait to be read (muted and stranger ones aside, as the
/// unread count leaves them out).
pub fn waiting(folder: &Folder, all: &[Chat]) -> u32 {
    let n = all
        .iter()
        .filter(|c| {
            folder.holds(c)
                && (c.unread > 0 || c.marked || c.mentioned)
                && (!c.muted || c.mentioned)
                && !c.stranger
        })
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: &str, kind: &str, group: bool) -> Chat {
        Chat {
            id: id.into(),
            kind: kind.into(),
            group,
            ts: 1,
            ..Chat::default()
        }
    }

    #[test]
    fn a_folder_holds_what_its_rules_and_names_say() {
        let work = Folder {
            id: 2,
            title: "Work".into(),
            groups: true,
            no_muted: true,
            include: ["42".to_string()].into(),
            exclude: ["-7".to_string()].into(),
            pinned: vec!["-9".into()],
            ..Folder::default()
        };
        assert!(work.holds(&chat("-5", "group", true)));
        assert!(work.holds(&chat("-6", "forum", true)));
        assert!(!work.holds(&chat("-8", "channel", true)));
        assert!(!work.holds(&chat("-7", "group", true)), "named out");
        assert!(work.holds(&chat("42", "", false)), "named in");
        assert!(
            !work.holds(&chat("43", "", false)),
            "a person, and no rule for people"
        );
        let muted = Chat {
            muted: true,
            ..chat("-5", "group", true)
        };
        assert!(!work.holds(&muted));
        let pinned = Chat {
            ts: 0,
            ..chat("-9", "channel", true)
        };
        let shown = work.chats(vec![chat("-5", "group", true), pinned]);
        assert_eq!(shown[0].id, "-9", "its pins at the top");
        assert!(shown[0].pinned && !shown[1].pinned);
    }

    #[test]
    fn contacts_and_strangers_are_told_apart() {
        let people = Folder {
            contacts: true,
            no_read: true,
            ..Folder::default()
        };
        let read = chat("1", "", false);
        let waiting = Chat {
            unread: 2,
            ..chat("1", "", false)
        };
        let stranger = Chat {
            unread: 2,
            stranger: true,
            ..chat("2", "", false)
        };
        assert!(!people.holds(&read), "read ones left out");
        assert!(people.holds(&waiting));
        assert!(!people.holds(&stranger));
        assert!(!people.holds(&Chat {
            unread: 1,
            ..chat("3", "bot", false)
        }));
    }
}
