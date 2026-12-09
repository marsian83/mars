use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::types::Replies;
use super::{Message, Store};

/// At most this many repliers are kept per message.
const REPLIERS: usize = 5;

impl Store {
    /// Adds a reply to `parent`'s replies (`in_chat`: sent to the chat too). Only one sent to
    /// the chat moves the chat's last line or counts toward its unread; a `live` one counts
    /// toward the replies' own unread while they're followed (ours reads them). False when
    /// we already had it.
    pub fn add_reply(
        &self,
        m: &Message,
        parent: &str,
        in_chat: bool,
        is_group: bool,
        live: bool,
    ) -> Result<bool> {
        let db = self.db.lock().unwrap();
        Self::chat_exists(&db, m.chat, is_group)?;
        let added = db.execute(
            "INSERT INTO messages (chat, id, sender, sender_name, from_me, ts, kind, text, quoted, quoted_id, status, raw, parent, in_chat)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) ON CONFLICT DO NOTHING",
            params![m.chat, m.id, m.sender, m.sender_name, m.from_me, m.ts, m.kind, m.text, m.quoted, m.quoted_id, m.status, m.raw, parent, in_chat],
        )? > 0;
        if !added {
            return Ok(false);
        }
        if !m.from_me && !m.sender_name.is_empty() && !m.sender.is_empty() {
            db.execute(
                "INSERT INTO people (id, push_name) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET push_name = excluded.push_name",
                params![m.sender, m.sender_name],
            )?;
        }
        if in_chat {
            let line = Self::last_line(&db, m, is_group);
            db.execute(
                "UPDATE chats SET last_ts = ?2, last_text = ?3 WHERE id = ?1 AND last_ts <= ?2",
                params![m.chat, m.ts, line],
            )?;
            if live && m.kind != "notice" {
                let unread = if m.from_me { "0" } else { "unread + 1" };
                db.execute(
                    &format!("UPDATE chats SET unread = {unread} WHERE id = ?1"),
                    params![m.chat],
                )?;
            }
        }
        if live && m.kind != "notice" {
            let unread = if m.from_me { "0" } else { "unread + 1" };
            db.execute(
                &format!("UPDATE replies SET unread = {unread} WHERE chat = ?1 AND parent = ?2 AND following = 1"),
                params![m.chat, parent],
            )?;
            if m.from_me {
                db.execute(
                    "UPDATE replies SET mentioned = 0 WHERE chat = ?1 AND parent = ?2",
                    params![m.chat, parent],
                )?;
            }
        }
        Ok(true)
    }

    /// What the service says of a message's replies: how many, the last one's time (s), who
    /// answered (the newest first), and (`None`: as it is) whether you follow them.
    pub fn set_replies(
        &self,
        chat: &str,
        parent: &str,
        count: u32,
        last_ts: i64,
        repliers: &[String],
        following: Option<bool>,
    ) -> Result<()> {
        let db = self.db.lock().unwrap();
        let repliers: Vec<&str> = repliers.iter().map(String::as_str).take(REPLIERS).collect();
        db.execute(
            "INSERT INTO replies (chat, parent, count, last_ts, repliers, following) VALUES (?1, ?2, ?3, ?4, ?5, COALESCE(?6, 0))
             ON CONFLICT (chat, parent) DO UPDATE SET count = excluded.count, last_ts = excluded.last_ts,
                repliers = excluded.repliers, following = COALESCE(?6, replies.following)",
            params![chat, parent, count, last_ts, repliers.join("\n"), following],
        )?;
        if following == Some(false) {
            db.execute(
                "UPDATE replies SET unread = 0, mentioned = 0 WHERE chat = ?1 AND parent = ?2",
                params![chat, parent],
            )?;
        }
        Ok(())
    }

    /// You follow a message's replies, or no longer.
    pub fn set_following(&self, chat: &str, parent: &str, following: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO replies (chat, parent, following) VALUES (?1, ?2, ?3)
             ON CONFLICT (chat, parent) DO UPDATE SET following = excluded.following",
            params![chat, parent, following],
        )?;
        if !following {
            db.execute(
                "UPDATE replies SET unread = 0, mentioned = 0 WHERE chat = ?1 AND parent = ?2",
                params![chat, parent],
            )?;
        }
        Ok(())
    }

    /// How far a message's replies were read (the service's mark), and how many are left
    /// unread; none left clears their mention.
    pub fn set_replies_read(
        &self,
        chat: &str,
        parent: &str,
        read_ts: &str,
        unread: u32,
    ) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO replies (chat, parent, read_ts, unread) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (chat, parent) DO UPDATE SET read_ts = excluded.read_ts, unread = excluded.unread,
                mentioned = CASE WHEN excluded.unread = 0 THEN 0 ELSE replies.mentioned END",
            params![chat, parent, read_ts, unread],
        )?;
        Ok(())
    }

    /// How many of a message's replies we hold.
    pub fn held_replies(&self, chat: &str, parent: &str) -> u32 {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat = ?1 AND parent = ?2",
            params![chat, parent],
            |row| row.get(0),
        )
        .unwrap_or(0)
    }

    /// Something unread among a message's replies names you.
    pub fn set_replies_mentioned(&self, chat: &str, parent: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE replies SET mentioned = 1 WHERE chat = ?1 AND parent = ?2",
            params![chat, parent],
        )?;
        Ok(())
    }

    /// What is kept of a message's replies, if anything.
    pub fn replies_of(&self, chat: &str, parent: &str) -> Option<Replies> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT count, last_ts, repliers, following, unread, mentioned, read_ts FROM replies WHERE chat = ?1 AND parent = ?2",
            params![chat, parent],
            |row| {
                Ok(Replies {
                    count: row.get(0)?,
                    last_ts: row.get(1)?,
                    repliers: row.get::<_, String>(2)?.lines().map(str::to_string).collect(),
                    following: row.get(3)?,
                    unread: row.get(4)?,
                    mentioned: row.get(5)?,
                    read_ts: row.get(6)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    /// The replies you follow, as (chat, parent): those with something unread first, then
    /// the latest answered.
    pub fn followed_replies(&self, limit: u32) -> Result<Vec<(String, String)>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare_cached(
            "SELECT chat, parent FROM replies WHERE following = 1 ORDER BY unread > 0 DESC, last_ts DESC LIMIT ?1",
        )?;
        let rows = query.query_map(params![limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replies you follow and haven't read, in all; and whether one of them names you.
    pub fn unread_replies(&self) -> (u32, bool) {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT COALESCE(SUM(unread), 0), COALESCE(MAX(mentioned), 0) FROM replies WHERE following = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or((0, false))
    }

    /// Of the replies you follow in a chat, how many you haven't read, and the message whose
    /// unread replies came last (its parent's id, and the newest reply held: id and time).
    pub fn unread_replies_in(&self, chat: &str) -> (u32, Option<(String, String, i64)>) {
        let db = self.db.lock().unwrap();
        let total: u32 = db
            .query_row(
                "SELECT COALESCE(SUM(unread), 0) FROM replies WHERE chat = ?1 AND following = 1 AND unread > 0",
                params![chat],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if total == 0 {
            return (0, None);
        }
        let newest = db
            .query_row(
                "SELECT r.parent, m.id, m.ts FROM replies r JOIN messages m ON m.chat = r.chat AND m.parent = r.parent
                 WHERE r.chat = ?1 AND r.following = 1 AND r.unread > 0 ORDER BY m.ts DESC, m.id DESC LIMIT 1",
                params![chat],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .ok()
            .flatten();
        (total, newest)
    }

    /// The newest of a message's replies we hold, as (id, time).
    pub fn newest_reply(&self, chat: &str, parent: &str) -> Option<(String, i64)> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT id, ts FROM messages WHERE chat = ?1 AND parent = ?2 ORDER BY ts DESC, id DESC LIMIT 1",
            params![chat, parent],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()
        .flatten()
    }
}
