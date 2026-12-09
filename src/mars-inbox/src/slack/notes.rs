//! Slack's notifications, as its own settings say: DMs and group DMs always count and
//! notify; a channel only for a mention of you, @here or @channel (unless the channel
//! silences them), one of your groups or one of your keywords, unless it is set to
//! everything; nothing at all from a muted one. Other channel messages make it unread without
//! a count (the store's quiet groups). Followed replies count on the Threads row and notify.
//! A notification's Reply answers where the message was: in the chat, or among the replies.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use log::error;
use serde_json::Value;

use super::Sl;
use crate::chat_notes;
use crate::notify::Outcome;

/// What a chat notifies for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Everything,
    Mentions,
    Nothing,
}

impl Level {
    fn of(word: &str) -> Option<Level> {
        match word {
            "everything" | "all" => Some(Level::Everything),
            "mentions_dms" | "mentions" => Some(Level::Mentions),
            "nothing" | "none" => Some(Level::Nothing),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChannelPrefs {
    /// Its own level (`desktop`), where it has one.
    pub level: Option<Level>,
    pub muted: bool,
    /// @here and @channel don't count as mentions here.
    pub quiet_here: bool,
}

/// The account's notification settings (`all_notifications_prefs`, `muted_channels`).
#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    pub channels: HashMap<String, ChannelPrefs>,
    pub level: Level,
    pub group_dm_level: Level,
    pub keywords: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            channels: HashMap::new(),
            level: Level::Mentions,
            group_dm_level: Level::Everything,
            keywords: Vec::new(),
        }
    }
}

impl Prefs {
    /// From `all_notifications_prefs` (a JSON string, as Slack keeps it) and the older
    /// `muted_channels` list.
    pub fn parse(all: &str, muted_channels: &str) -> Prefs {
        let mut prefs = Prefs::default();
        let json: Value = serde_json::from_str(all).unwrap_or(Value::Null);
        let global = json.get("global");
        let word = |key: &str| {
            global
                .and_then(|g| g.get(key))
                .and_then(Value::as_str)
                .and_then(Level::of)
        };
        if let Some(level) = word("global_desktop") {
            prefs.level = level;
        }
        if let Some(level) = word("global_mpdm_desktop") {
            prefs.group_dm_level = level;
        }
        if let Some(keywords) = global
            .and_then(|g| g.get("global_keywords"))
            .and_then(Value::as_str)
        {
            prefs.keywords = keywords
                .split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(str::to_lowercase)
                .collect();
        }
        for (id, channel) in json
            .get("channels")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let flag = |key: &str| {
                channel
                    .get(key)
                    .is_some_and(|v| v.as_bool() == Some(true) || v.as_i64() == Some(1))
            };
            let level = channel
                .get("desktop")
                .and_then(Value::as_str)
                .and_then(Level::of);
            prefs.channels.insert(
                id.clone(),
                ChannelPrefs {
                    level,
                    muted: flag("muted"),
                    quiet_here: flag("suppress_at_channel"),
                },
            );
        }
        for id in muted_channels
            .split(',')
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            prefs.channels.entry(id.to_string()).or_default().muted = true;
        }
        prefs
    }

    pub fn muted(&self, chat: &str) -> bool {
        self.channels.get(chat).is_some_and(|c| c.muted)
    }

    /// What a chat of this kind notifies for.
    pub fn level(&self, chat: &str, kind: &str) -> Level {
        let own = self.channels.get(chat).and_then(|c| c.level);
        own.unwrap_or(match kind {
            "dm" => Level::Everything,
            "group-dm" => self.group_dm_level,
            _ => self.level,
        })
    }
}

/// What a message is to you.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Judged {
    /// It names you (or @here, one of your groups, a keyword): the chat shows "@" and counts.
    pub for_you: bool,
    pub notifies: bool,
}

/// Whom and what a message names, for judging it.
pub struct Naming<'a> {
    pub ids: &'a [String],
    pub text: &'a str,
}

/// What a message of someone else's in `chat` (of `kind`) is to you.
pub fn judge(
    prefs: &Prefs,
    chat: &str,
    kind: &str,
    naming: &Naming,
    me: &str,
    my_groups: &HashSet<String>,
) -> Judged {
    if prefs.muted(chat) {
        return Judged::default();
    }
    let level = prefs.level(chat, kind);
    let quiet_here = prefs.channels.get(chat).is_some_and(|c| c.quiet_here);
    let named = naming.ids.iter().any(|id| {
        id == me
            || my_groups.contains(id)
            || (!quiet_here && matches!(id.as_str(), "!here" | "!channel" | "!everyone"))
    });
    let for_you = named
        || prefs
            .keywords
            .iter()
            .any(|keyword| has_words(naming.text, keyword));
    let notifies = match level {
        Level::Everything => true,
        Level::Mentions => kind == "dm" || for_you,
        Level::Nothing => false,
    };
    // (a DM or group DM counts by being one: only a channel needs to be named in)
    Judged {
        for_you: for_you && !matches!(kind, "dm" | "group-dm"),
        notifies,
    }
}

/// `words` in `text` as whole words, in any case.
pub fn has_words(text: &str, words: &str) -> bool {
    let text = text.to_lowercase();
    let words = words.to_lowercase();
    if words.is_empty() {
        return false;
    }
    text.match_indices(&words).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + words.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// How a notification's key names replies: the chat and the parent, apart.
const BETWEEN: char = '/';

/// The key of a reply's notification ("C1/1700000000.000100"), and back.
pub fn key(chat: &str, parent: &str) -> String {
    if parent.is_empty() {
        chat.to_string()
    } else {
        format!("{chat}{BETWEEN}{parent}")
    }
}

pub fn split(key: &str) -> (&str, &str) {
    key.split_once(BETWEEN).unwrap_or((key, ""))
}

/// Shows a message (`line`) in its chat's notification, or its replies' (`parent`).
pub async fn show(
    sl: &Sl,
    chat: &str,
    parent: &str,
    title: &str,
    line: String,
    picture: Option<PathBuf>,
) {
    sl.notes
        .show(&key(chat, parent), title, line, picture.as_deref())
        .await;
}

/// A notification's button or reply: a reply's goes among its replies; Open opens the chat.
pub async fn on_outcome(sl: &Arc<Sl>, outcome: Outcome) {
    if let Outcome::Action(id, action) = &outcome
        && matches!(action.as_str(), "default" | "reply")
        && let Some(key) = sl.notes.chat_of(*id)
        && key.contains(BETWEEN)
    {
        let (chat, parent) = split(&key);
        if let Some(bus) = sl.bus.get() {
            bus.open(chat).await;
            bus.open_replies(chat, parent).await;
        }
        return;
    }
    if let Outcome::Replied(id, _) = &outcome
        && sl.notes.chat_of(*id).is_none()
    {
        error!("a reply to a notification that is gone");
    }
    chat_notes::on_outcome(&**sl, &sl.notes, sl.bus.get(), outcome).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs() -> Prefs {
        Prefs::parse(
            r#"{"channels": {"C_ALL": {"desktop": "everything", "muted": false},
                             "C_QUIET": {"desktop": "nothing"},
                             "C_MUTED": {"muted": true},
                             "C_HERE": {"suppress_at_channel": true},
                             "G_ONE": {"desktop": "mentions_dms"}},
                "global": {"global_desktop": "mentions_dms", "global_mpdm_desktop": "everything",
                           "global_keywords": "deploy, Release Notes,", "desktop_sound": "x"}}"#,
            "C_OLD,",
        )
    }

    fn judged(chat: &str, kind: &str, ids: &[&str], text: &str) -> Judged {
        let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        let groups: HashSet<String> = ["S_MINE".to_string()].into();
        judge(
            &prefs(),
            chat,
            kind,
            &Naming { ids: &ids, text },
            "U_ME",
            &groups,
        )
    }

    #[test]
    fn prefs_are_read_as_slack_keeps_them() {
        let prefs = prefs();
        assert_eq!(
            (prefs.level, prefs.group_dm_level),
            (Level::Mentions, Level::Everything)
        );
        assert_eq!(prefs.keywords, ["deploy", "release notes"]);
        assert!(prefs.muted("C_MUTED") && prefs.muted("C_OLD") && !prefs.muted("C_ALL"));
        assert_eq!(prefs.level("C_ALL", "channel"), Level::Everything);
        assert_eq!(prefs.level("C_OTHER", "channel"), Level::Mentions);
        assert_eq!(prefs.level("D1", "dm"), Level::Everything);
        assert_eq!(Prefs::parse("not json", ""), Prefs::default());
    }

    #[test]
    fn what_counts_and_notifies() {
        let no = Judged::default();
        let named = Judged {
            for_you: true,
            notifies: true,
        };
        // DMs and group DMs notify; their count comes from being one
        assert_eq!(
            judged("D1", "dm", &[], "hi"),
            Judged {
                for_you: false,
                notifies: true
            }
        );
        assert_eq!(
            judged("G1", "group-dm", &[], "hi"),
            Judged {
                for_you: false,
                notifies: true
            }
        );
        assert_eq!(
            judged("G_ONE", "group-dm", &[], "hi"),
            Judged {
                for_you: false,
                notifies: false
            }
        );
        assert_eq!(
            judged("G_ONE", "group-dm", &["U_ME"], "@Me"),
            Judged {
                for_you: false,
                notifies: true
            }
        );
        // a channel: only what's for you
        assert_eq!(judged("C1", "channel", &[], "hello all"), no);
        assert_eq!(judged("C1", "channel", &["U_ME"], "@Me hi"), named);
        assert_eq!(judged("C1", "channel", &["U_OTHER"], "@Frank hi"), no);
        assert_eq!(judged("C1", "private", &["!here"], "@here"), named);
        assert_eq!(judged("C1", "channel", &["S_MINE"], "@eng"), named);
        assert_eq!(judged("C1", "channel", &["S_THEIRS"], "@ops"), no);
        assert_eq!(judged("C1", "channel", &[], "Deploy done"), named);
        assert_eq!(
            judged("C1", "channel", &[], "the release notes are up"),
            named
        );
        assert_eq!(judged("C1", "channel", &[], "redeployed"), no);
        // the channel's own settings
        assert_eq!(
            judged("C_ALL", "channel", &[], "hello"),
            Judged {
                for_you: false,
                notifies: true
            }
        );
        assert_eq!(
            judged("C_QUIET", "channel", &["U_ME"], "@Me"),
            Judged {
                for_you: true,
                notifies: false
            }
        );
        assert_eq!(judged("C_HERE", "channel", &["!channel"], "@channel"), no);
        assert_eq!(judged("C_HERE", "channel", &["U_ME"], "@Me"), named);
        assert_eq!(judged("C_MUTED", "channel", &["U_ME"], "@Me"), no);
        assert_eq!(judged("C_OLD", "dm", &[], "x"), no);
    }

    #[test]
    fn keys_of_replies_notifications() {
        assert_eq!(key("C1", ""), "C1");
        assert_eq!(key("C1", "17.1"), "C1/17.1");
        assert_eq!(split("C1/17.1"), ("C1", "17.1"));
        assert_eq!(split("D1"), ("D1", ""));
        assert!(has_words("Ship it, Deploy!", "deploy"));
        assert!(!has_words("", "deploy") && !has_words("x", ""));
    }
}
