use crate::clock::unix_now;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde_json::json;

use super::sl::VIEWING_FOR;
use super::sync::{self, THREADS};
use super::{Sl, notes, replies};
use crate::lock::lock;
use crate::store::ChatFacts;

const TYPING_EVERY: Duration = Duration::from_secs(3);

impl Sl {
    pub(super) async fn mark_chat_read(&self, chat: &str) -> Result<()> {
        let (chat, parent) = notes::split(chat);
        if !parent.is_empty() {
            return replies::mark_read(&self.arc()?, chat, parent).await;
        }
        if chat == THREADS {
            return Ok(());
        }
        if !chat.starts_with('~') {
            self.mark_on_slack(chat).await?;
        }
        self.store.set_read(chat)?;
        self.notes.forget(chat).await;
        self.chat_changed(chat).await;
        Ok(())
    }

    async fn mark_on_slack(&self, chat: &str) -> Result<()> {
        let latest = lock(&self.marks)
            .get(chat)
            .map(|(_, latest)| latest.clone())
            .unwrap_or_default();
        let newest = self
            .store
            .newest(chat)
            .map(|(id, _)| id)
            .unwrap_or_default();
        let ts = if sync::later(&latest, &newest) {
            latest
        } else {
            newest
        };
        if !ts.is_empty() {
            self.api()?
                .call("conversations.mark", &[("channel", chat), ("ts", &ts)])
                .await?;
            lock(&self.marks).entry(chat.to_string()).or_default().0 = ts;
        }
        Ok(())
    }

    pub(super) async fn mark_chat_unread(&self, chat: &str) -> Result<()> {
        let Some((newest, _)) = self.store.newest(chat) else {
            bail!("nothing here to mark unread")
        };
        if !chat.starts_with('~') {
            let before = sync::just_before(&newest);
            self.api()?
                .call("conversations.mark", &[("channel", chat), ("ts", &before)])
                .await?;
            lock(&self.marks).entry(chat.to_string()).or_default().0 = before;
        }
        let kind = self.store.kind(chat);
        self.store
            .describe_chat(chat, kind != "dm", ChatFacts::unread(1))?;
        self.store.set_marked(chat, kind != "dm", true)?;
        self.chat_changed(chat).await;
        Ok(())
    }

    pub(super) async fn edit_message(
        &self,
        chat: &str,
        message: &str,
        written: &str,
    ) -> Result<()> {
        let answer = self
            .api()?
            .call(
                "chat.update",
                &[
                    ("channel", chat),
                    ("ts", message),
                    ("text", written),
                    ("link_names", "true"),
                ],
            )
            .await?;
        if let Some(changed) = answer.get("message") {
            let mut changed = changed.clone();
            if changed.get("ts").is_none() {
                changed["ts"] = json!(message);
            }
            if changed.get("edited").is_none() {
                changed["edited"] = json!({"user": self.me_id(), "ts": unix_now().to_string()});
            }
            if let Some((incoming, _)) = sync::keep(self, chat, &changed, false)? {
                self.store.edit_message(chat, message, &incoming.text)?;
            }
        }
        self.announce(chat, message).await;
        self.chat_changed(chat).await;
        Ok(())
    }

    pub(super) async fn delete_message(&self, chat: &str, message: &str) -> Result<()> {
        self.api()?
            .call("chat.delete", &[("channel", chat), ("ts", message)])
            .await?;
        let has_replies = self
            .store
            .replies_of(chat, message)
            .is_some_and(|r| r.count > 0);
        let gone = if has_replies {
            self.store.revoke_message(chat, message)?
        } else {
            self.store.delete_message(chat, message)?
        };
        if gone && let Some(bus) = self.bus.get() {
            if has_replies {
                self.announce(chat, message).await;
            } else {
                bus.deleted(chat, message).await;
            }
            bus.chat_changed(chat).await;
        }
        Ok(())
    }

    pub(super) fn tell_typing(&self, chat: &str) {
        {
            let mut sent = lock(&self.typing_sent);
            if sent.get(chat).is_some_and(|at| at.elapsed() < TYPING_EVERY) {
                return;
            }
            sent.insert(chat.to_string(), Instant::now());
        }
        let mut frame = json!({"id": self.next_id(), "type": "typing", "channel": chat});
        {
            let replies = lock(&self.viewing_replies);
            if replies.0 == chat && !replies.1.is_empty() && replies.2.elapsed() < VIEWING_FOR {
                frame["thread_ts"] = json!(replies.1);
            }
        }
        self.send_frame(&frame);
    }

    pub(super) fn reply_target(&self, chat: &str, reply_to: &str) -> (String, String) {
        let (chat, parent) = notes::split(chat);
        if !parent.is_empty() || reply_to.is_empty() {
            return (chat.to_string(), parent.to_string());
        }
        let parent = self
            .store
            .message(chat, reply_to)
            .ok()
            .flatten()
            .map(|m| m.parent)
            .filter(|p| !p.is_empty());
        (
            chat.to_string(),
            parent.unwrap_or_else(|| reply_to.to_string()),
        )
    }
}
