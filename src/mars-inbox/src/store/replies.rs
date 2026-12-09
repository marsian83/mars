use crate::lock::lock;
use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::types::Replies;
use super::{Message, Store};

const REPLIERS: usize = 5;

#[derive(Clone, Copy)]
pub(crate) struct Thread<'a> {
    pub(crate) parent: &'a str,
    pub(crate) in_chat: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct ThreadSummary<'a> {
    pub(crate) count: u32,
    pub(crate) last_ts: i64,
    pub(crate) repliers: &'a [String],
    pub(crate) following: Option<bool>,
}

impl Store {
    pub(crate) fn add_reply(
        &self,
        m: Message<'_>,
        thread: Thread<'_>,
        is_group: bool,
        live: bool,
    ) -> Result<bool> {
        let Thread { parent, in_chat } = thread;
        let db = lock(&self.db);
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

    pub(crate) fn set_replies(
        &self,
        chat: &str,
        parent: &str,
        summary: ThreadSummary<'_>,
    ) -> Result<()> {
        let ThreadSummary {
            count,
            last_ts,
            repliers,
            following,
        } = summary;
        let db = lock(&self.db);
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

    pub(crate) fn set_following(&self, chat: &str, parent: &str, following: bool) -> Result<()> {
        let db = lock(&self.db);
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

    pub(crate) fn set_replies_read(
        &self,
        chat: &str,
        parent: &str,
        read_ts: &str,
        unread: u32,
    ) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "INSERT INTO replies (chat, parent, read_ts, unread) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (chat, parent) DO UPDATE SET read_ts = excluded.read_ts, unread = excluded.unread,
                mentioned = CASE WHEN excluded.unread = 0 THEN 0 ELSE replies.mentioned END",
            params![chat, parent, read_ts, unread],
        )?;
        Ok(())
    }

    pub(crate) fn held_replies(&self, chat: &str, parent: &str) -> u32 {
        let db = lock(&self.db);
        db.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat = ?1 AND parent = ?2",
            params![chat, parent],
            |row| row.get(0),
        )
        .unwrap_or(0)
    }

    pub(crate) fn set_replies_mentioned(&self, chat: &str, parent: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE replies SET mentioned = 1 WHERE chat = ?1 AND parent = ?2",
            params![chat, parent],
        )?;
        Ok(())
    }

    pub(crate) fn replies_of(&self, chat: &str, parent: &str) -> Option<Replies> {
        let db = lock(&self.db);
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

    pub(crate) fn followed_replies(&self, limit: u32) -> Result<Vec<(String, String)>> {
        let db = lock(&self.db);
        let mut query = db.prepare_cached(
            "SELECT chat, parent FROM replies WHERE following = 1 ORDER BY unread > 0 DESC, last_ts DESC LIMIT ?1",
        )?;
        let rows = query.query_map(params![limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn unread_replies(&self) -> (u32, bool) {
        let db = lock(&self.db);
        db.query_row(
            "SELECT COALESCE(SUM(unread), 0), COALESCE(MAX(mentioned), 0) FROM replies WHERE following = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or((0, false))
    }

    pub(crate) fn unread_replies_in(&self, chat: &str) -> (u32, Option<(String, String, i64)>) {
        let db = lock(&self.db);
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

    pub(crate) fn newest_reply(&self, chat: &str, parent: &str) -> Option<(String, i64)> {
        let db = lock(&self.db);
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
