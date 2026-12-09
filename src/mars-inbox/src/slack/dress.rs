use crate::clock::unix_now;
use serde_json::Value;

use super::sync::{ACTIVITY, SCHEDULED};
use super::{Sl, availability, files, orgs, people, reactions, text, unfurls};
use crate::lock::lock;
use crate::store::Shown;

const MEDIA_KINDS: [&str; 5] = ["image", "video", "voice", "audio", "document"];
const BROADCAST_MENTIONS: [&str; 3] = ["!here", "!channel", "!everyone"];
const UNKNOWN_SENDER_MARK: &str = "~\u{202f}";

fn owned_text(raw: &Value, key: &str) -> String {
    raw.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

impl Sl {
    pub(super) fn dress_in(&self, chat: &str, shown: &mut Shown) {
        let Ok(Some((Some(raw), _))) = self.store.raw(chat, &shown.id) else {
            return;
        };
        let Ok(raw) = serde_json::from_slice::<Value>(&raw) else {
            return;
        };
        if chat == SCHEDULED {
            self.dress_scheduled(shown, &raw);
        } else if chat == ACTIVITY {
            self.dress_activity(shown, &raw);
        } else {
            self.dress_message(chat, shown, &raw);
        }
    }

    fn dress_scheduled(&self, shown: &mut Shown, raw: &Value) {
        let origin = owned_text(raw, "_origin");
        self.dress_message(&origin, shown, raw);
        shown.scheduled = shown.ts;
        shown.parent = owned_text(raw, "_parent");
        shown.origin_name = self.chat_title(&origin);
        shown.origin = origin;
    }

    fn dress_activity(&self, shown: &mut Shown, raw: &Value) {
        let origin = owned_text(raw, "_origin");
        self.dress_message(&origin, shown, raw);
        shown.origin_name = self.chat_title(&origin);
        shown.origin = origin;
        shown.activity = owned_text(raw, "_activity");
        let reacted = owned_text(raw, "_emoji");
        if reacted.is_empty() {
            return;
        }
        if self.is_custom(&reacted) {
            shown.reactions = format!(":{reacted}:");
            if !shown.emoji.iter().any(|(name, _)| *name == shown.reactions) {
                shown
                    .emoji
                    .push((shown.reactions.clone(), self.emoji_file(&reacted)));
            }
        } else {
            shown.reactions = reactions::shown_as(&reacted);
        }
        shown.yours.clear();
        shown.reacted.clear();
    }

    fn dress_message(&self, chat: &str, shown: &mut Shown, raw: &Value) {
        let me = self.me_id();
        let read = text::read_message(raw, &self.names());
        if shown.kind != "deleted" {
            self.dress_words(shown, &read.text, &read.mention_ids, &me);
            read.mentions.clone_into(&mut shown.mentions);
            read.mention_ids.clone_into(&mut shown.mention_ids);
            read.links.clone_into(&mut shown.links);
        }
        self.dress_sender_name(shown, raw);
        if raw.get("edited").is_some() {
            shown.edited = true;
        }
        let sender_emoji = self
            .people
            .get(&shown.sender)
            .map(|person| person.status_emoji)
            .unwrap_or_default();
        let seen = reactions::seen(raw, &me, |name| self.is_custom(name));
        shown.reactions = seen.line;
        shown.reacted = seen.yours.first().cloned().unwrap_or_default();
        shown.yours = seen.yours;
        files::dress(raw, shown);
        unfurls::dress(self, chat, raw, shown);
        if !shown.me && shown.sender.starts_with(['U', 'W']) {
            shown.org = orgs::of_person(self, &shown.sender);
        }
        self.dress_repliers(chat, shown);
        self.dress_custom_emoji(shown, read.emoji, seen.custom);
        if !sender_emoji.is_empty() {
            self.dress_status_emoji(shown);
        }
    }

    fn dress_words(&self, shown: &mut Shown, words: &str, mention_ids: &[String], me: &str) {
        if MEDIA_KINDS.contains(&shown.kind.as_str()) || !words.trim().is_empty() {
            words.clone_into(&mut shown.text);
        }
        let groups = lock(&self.my_groups).clone();
        shown.for_you = !shown.me
            && mention_ids.iter().any(|id| {
                id == me || groups.contains(id) || BROADCAST_MENTIONS.contains(&id.as_str())
            });
    }

    fn dress_sender_name(&self, shown: &mut Shown, raw: &Value) {
        if shown.sender.is_empty() || shown.me {
            return;
        }
        let own = raw
            .get("username")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty());
        shown.name = match (own, self.people.name(&shown.sender)) {
            (Some(own), _) => own.to_string(),
            (None, Some(name)) => name,
            (None, None) => shown
                .name
                .trim_start_matches(UNKNOWN_SENDER_MARK)
                .to_string(),
        };
    }

    fn dress_repliers(&self, chat: &str, shown: &mut Shown) {
        if shown.replies > 0
            && let Some(replies) = self.store.replies_of(chat, &shown.id)
        {
            shown.repliers = replies
                .repliers
                .iter()
                .map(|id| (self.person_name(id), people::picture(self, id)))
                .collect();
        }
    }

    fn dress_custom_emoji(
        &self,
        shown: &mut Shown,
        from_text: Vec<String>,
        from_reactions: Vec<String>,
    ) {
        let mut custom = from_text;
        for name in from_reactions {
            if !custom.contains(&name) {
                custom.push(name);
            }
        }
        shown.emoji = custom
            .iter()
            .map(|name| (format!(":{name}:"), self.emoji_file(name)))
            .collect();
    }

    fn dress_status_emoji(&self, shown: &mut Shown) {
        let status = availability::of(self, &shown.sender, unix_now());
        if status.status_emoji.starts_with(':')
            && !shown
                .emoji
                .iter()
                .any(|(name, _)| *name == status.status_emoji)
        {
            shown
                .emoji
                .push((status.status_emoji.clone(), status.status_emoji_file));
        }
        shown.sender_emoji = status.status_emoji;
    }

    pub(super) fn unread_replies(&self, chat: &str) -> (u32, i64, String, String) {
        let (count, newest) = self.store.unread_replies_in(chat);
        let Some((parent, id, ts)) = newest else {
            return (count, 0, String::new(), String::new());
        };
        let line = match self.store.message(chat, &id).ok().flatten() {
            Some(mut reply) => {
                self.dress_in(chat, &mut reply);
                let who = if reply.me {
                    "You".to_string()
                } else {
                    self.person_name(&reply.sender)
                };
                let first = who.split_whitespace().next().unwrap_or(&who).to_string();
                format!("{first}: {}", crate::store::preview(&reply.text))
            }
            None => String::new(),
        };
        (count, ts, line, parent)
    }
}
