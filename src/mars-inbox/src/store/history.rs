use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::names::title;
use super::types::Oldest;
use super::{Shown, Store};

impl Store {
    fn shown(row: &rusqlite::Row) -> rusqlite::Result<Shown> {
        Ok(Shown {
            id: row.get(0)?,
            sender: row.get(1)?,
            name: {
                let (sender, pushed): (String, String) = (row.get(1)?, row.get(2)?);
                let (saved, own, number): (String, String, String) =
                    (row.get(12)?, row.get(13)?, row.get(14)?);
                // (the name it came with, where we have kept none of theirs)
                let own = if own.is_empty() { pushed } else { own };
                if sender.is_empty() {
                    String::new()
                } else {
                    title(&saved, &own, &number, &sender, true, false)
                }
            },
            me: row.get(3)?,
            ts: row.get(4)?,
            kind: row.get(5)?,
            text: row.get(6)?,
            quoted: row.get(7)?,
            status: row.get(8)?,
            media: row.get(9)?,
            reactions: row.get(10)?,
            edited: row.get(11)?,
            starred: row.get(15)?,
            reacted: row.get(16)?,
            parent: row.get(17)?,
            in_chat: row.get(18)?,
            replies: row.get(19)?,
            last_reply: row.get(20)?,
            // (ids for now: `name_repliers` names them)
            repliers: row
                .get::<_, String>(21)?
                .lines()
                .map(|id| (id.to_string(), String::new()))
                .collect(),
            following: row.get(22)?,
            unread_replies: row.get(23)?,
            quoted_id: row.get(24)?,
            ..Shown::default()
        })
    }

    // The sender's name: the address book's, else their own, else their number where we know it.
    const SHOWN: &str = concat!(
        "SELECT m.id, m.sender, m.sender_name,
            m.from_me, m.ts, m.kind, m.text, m.quoted, m.status, m.media,
            COALESCE((SELECT group_concat(emoji || CASE WHEN n > 1 THEN ' ' || n ELSE '' END, ' ') FROM
                (SELECT emoji, COUNT(*) n FROM reactions r WHERE r.chat = m.chat AND r.message = m.id
                 GROUP BY emoji ORDER BY n DESC, emoji)), ''),
            m.edited, ",
        known!("m.sender"),
        ", m.starred,
            COALESCE((SELECT emoji FROM reactions r WHERE r.chat = m.chat AND r.message = m.id AND r.sender = ''), ''),
            m.parent, m.in_chat, COALESCE(rp.count, 0), COALESCE(rp.last_ts, 0), COALESCE(rp.repliers, ''),
            COALESCE(rp.following, 0), COALESCE(rp.unread, 0), m.quoted_id
            FROM messages m LEFT JOIN replies rp ON rp.chat = m.chat AND rp.parent = m.id"
    );

    /// The `limit` messages up to `before` (s; 0 for the newest), oldest first. A page
    /// ends on a second that the next one starts with: ask from the oldest shown, and
    /// skip the ones already had. Replies are left out, but those sent to the chat too.
    pub fn messages(&self, chat: &str, before: i64, limit: u32) -> Result<Vec<Shown>> {
        let db = self.db.lock().unwrap();
        let me = Self::me(&db);
        let before = if before <= 0 { i64::MAX } else { before };
        let sql = format!(
            "{} WHERE m.chat = ?1 AND m.ts <= ?2 AND (m.parent = '' OR m.in_chat = 1) ORDER BY m.ts DESC, m.id DESC LIMIT ?3",
            Self::SHOWN
        );
        let mut query = db.prepare_cached(&sql)?;
        let rows = query.query_map(params![chat, before, limit], Self::shown)?;
        let mut rows: Vec<Shown> = rows.collect::<rusqlite::Result<_>>()?;
        rows.reverse();
        for row in &mut rows {
            Self::name_mentions(&db, row, &me, chat.ends_with("@g.us"));
            Self::name_repliers(&db, row);
        }
        Ok(rows)
    }

    /// A message's replies, as `messages` pages a chat: the `limit` up to `before` (s; 0 for
    /// the newest), oldest first.
    pub fn replies(&self, chat: &str, parent: &str, before: i64, limit: u32) -> Result<Vec<Shown>> {
        let db = self.db.lock().unwrap();
        let me = Self::me(&db);
        let before = if before <= 0 { i64::MAX } else { before };
        let sql = format!(
            "{} WHERE m.chat = ?1 AND m.parent = ?2 AND m.ts <= ?3 ORDER BY m.ts DESC, m.id DESC LIMIT ?4",
            Self::SHOWN
        );
        let mut query = db.prepare_cached(&sql)?;
        let rows = query.query_map(params![chat, parent, before, limit], Self::shown)?;
        let mut rows: Vec<Shown> = rows.collect::<rusqlite::Result<_>>()?;
        rows.reverse();
        for row in &mut rows {
            Self::name_mentions(&db, row, &me, chat.ends_with("@g.us"));
        }
        Ok(rows)
    }

    pub fn message(&self, chat: &str, id: &str) -> Result<Option<Shown>> {
        let db = self.db.lock().unwrap();
        let sql = format!("{} WHERE m.chat = ?1 AND m.id = ?2", Self::SHOWN);
        let mut shown = db
            .query_row(&sql, params![chat, id], Self::shown)
            .optional()?;
        if let Some(shown) = shown.as_mut() {
            Self::name_mentions(&db, shown, &Self::me(&db), chat.ends_with("@g.us"));
            Self::name_repliers(&db, shown);
        }
        Ok(shown)
    }

    /// Messages whose text has `query` in it (any case), the newest first: (chat, message).
    /// `chat` empty: in every chat.
    pub fn search(&self, chat: &str, query: &str, limit: u32) -> Result<Vec<(String, String)>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let db = self.db.lock().unwrap();
        let pattern = format!(
            "%{}%",
            query
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let mut q = db.prepare_cached(
            "SELECT chat, id FROM messages WHERE (?1 = '' OR chat = ?1) AND kind NOT IN ('notice', 'deleted')
             AND text LIKE ?2 ESCAPE '\\' ORDER BY ts DESC LIMIT ?3",
        )?;
        let rows = q.query_map(params![chat, pattern, limit], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The chats holding a message by this id, but those whose id starts with `except`:
    /// for a service whose deletions name only the message (Telegram, outside channels).
    pub fn chats_with(&self, message: &str, except: &str) -> Result<Vec<String>> {
        let db = self.db.lock().unwrap();
        let mut query =
            db.prepare_cached("SELECT chat FROM messages WHERE id = ?1 AND (?2 = '' OR substr(chat, 1, length(?2)) != ?2)")?;
        let rows = query.query_map(params![message, except], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The newest message of a chat we hold (replies left out but those sent to the chat
    /// too), as (id, time).
    pub fn newest(&self, chat: &str) -> Option<(String, i64)> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT id, ts FROM messages WHERE chat = ?1 AND (parent = '' OR in_chat = 1) ORDER BY ts DESC, id DESC LIMIT 1",
            params![chat],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()
        .flatten()
    }

    /// The ids of a chat's newest messages we hold, the newest first.
    pub fn newest_ids(&self, chat: &str, limit: u32) -> Result<Vec<String>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare_cached(
            "SELECT id FROM messages WHERE chat = ?1 ORDER BY ts DESC, id DESC LIMIT ?2",
        )?;
        let rows = query.query_map(params![chat, limit], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The newest incoming messages of a chat, as (id, sender): what a read receipt names.
    pub fn unread_messages(&self, chat: &str) -> Result<Vec<(String, String)>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare_cached(
            "SELECT id, sender FROM messages WHERE chat = ?1 AND from_me = 0
             ORDER BY ts DESC LIMIT (SELECT MAX(unread, 1) FROM chats WHERE id = ?1)",
        )?;
        let rows = query.query_map(params![chat], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many messages of a chat we hold, and the oldest as (id, from me, time).
    pub fn oldest(&self, chat: &str) -> Result<(u32, Option<Oldest>)> {
        let db = self.db.lock().unwrap();
        let count = db.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat = ?1",
            params![chat],
            |row| row.get(0),
        )?;
        let oldest = db
            .query_row(
                "SELECT id, from_me, ts FROM messages WHERE chat = ?1 ORDER BY ts ASC, id ASC LIMIT 1",
                params![chat],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        Ok((count, oldest))
    }

    /// The oldest message of a chat we hold, replies left out (but those sent to the chat
    /// too), as (id, time).
    pub fn oldest_in_chat(&self, chat: &str) -> Option<(String, i64)> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT id, ts FROM messages WHERE chat = ?1 AND (parent = '' OR in_chat = 1) ORDER BY ts ASC, id ASC LIMIT 1",
            params![chat],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()
        .flatten()
    }

    /// The oldest message we hold of one thread in a chat (a forum's topic), by number: what
    /// `topic_of` (read from its raw form) says it's in. 0 when we hold none.
    pub fn oldest_in_topic(
        &self,
        chat: &str,
        topic: u32,
        topic_of: impl Fn(&[u8]) -> Option<u32>,
    ) -> i32 {
        let db = self.db.lock().unwrap();
        let Ok(mut query) = db.prepare(
            "SELECT id, raw FROM messages WHERE chat = ?1 AND raw IS NOT NULL ORDER BY ts ASC",
        ) else {
            return 0;
        };
        let Ok(rows) = query.query_map(params![chat], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        }) else {
            return 0;
        };
        rows.flatten()
            .find(|(_, raw)| topic_of(raw) == Some(topic))
            .and_then(|(id, _)| id.parse().ok())
            .unwrap_or(0)
    }
}
