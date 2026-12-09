use crate::lock::lock;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use super::{Message, STATUS_CHAT, Store, preview, status};

#[derive(Clone, Copy)]
pub(crate) struct Rewrite<'a> {
    pub(crate) ts: i64,
    pub(crate) text: &'a str,
    pub(crate) raw: &'a [u8],
}

impl Store {
    pub(super) fn chat_exists(db: &Connection, chat: &str, is_group: bool) -> rusqlite::Result<()> {
        db.execute(
            "INSERT INTO chats (id, is_group) VALUES (?1, ?2) ON CONFLICT (id) DO NOTHING",
            params![chat, is_group],
        )?;
        Ok(())
    }

    pub(super) fn last_line(db: &Connection, m: Message<'_>, is_group: bool) -> String {
        let text = preview(m.text);
        if m.kind == "notice" {
            return text;
        }
        if m.from_me {
            return format!("You: {text}");
        }
        if !is_group {
            return text;
        }
        let known: Option<String> = db
            .query_row(
                "SELECT COALESCE(NULLIF(name, ''), NULLIF(push_name, '')) FROM people WHERE id = ?1",
                params![m.sender],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten();
        let who = known.as_deref().unwrap_or(m.sender_name);
        match who.split_whitespace().next() {
            Some(first) => format!("{first}: {text}"),
            None => text,
        }
    }

    pub(crate) fn add_message(&self, m: Message<'_>, is_group: bool, live: bool) -> Result<bool> {
        let db = lock(&self.db);
        Self::chat_exists(&db, m.chat, is_group)?;
        let added = db.execute(
            "INSERT INTO messages (chat, id, sender, sender_name, from_me, ts, kind, text, quoted, quoted_id, status, raw)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) ON CONFLICT DO NOTHING",
            params![m.chat, m.id, m.sender, m.sender_name, m.from_me, m.ts, m.kind, m.text, m.quoted, m.quoted_id, m.status, m.raw],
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
        if m.chat == STATUS_CHAT {
            return Ok(true);
        }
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
        Ok(true)
    }

    pub(crate) fn set_status(&self, chat: &str, id: &str, status: u32) -> Result<bool> {
        let db = lock(&self.db);
        let moved = db.execute(
            "UPDATE messages SET status = ?3 WHERE chat = ?1 AND id = ?2 AND from_me = 1
             AND (status < ?3 OR status = 9 OR (?3 = 9 AND status = 0))",
            params![chat, id, status],
        )?;
        Ok(moved > 0)
    }

    pub(crate) fn edit_message(&self, chat: &str, id: &str, text: &str) -> Result<bool> {
        let db = lock(&self.db);
        let was: Option<(String, i64)> = db
            .query_row(
                "SELECT text, ts FROM messages WHERE chat = ?1 AND id = ?2",
                params![chat, id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((was, ts)) = was else {
            return Ok(false);
        };
        db.execute(
            "UPDATE messages SET text = ?3, edited = 1 WHERE chat = ?1 AND id = ?2",
            params![chat, id, text],
        )?;
        db.execute(
            "UPDATE chats SET last_text = substr(last_text, 1, length(last_text) - length(?3)) || ?4
             WHERE id = ?1 AND last_ts = ?2 AND substr(last_text, -length(?3)) = ?3",
            params![chat, ts, preview(&was), preview(text)],
        )?;
        Ok(true)
    }

    pub(crate) fn revoke_message(&self, chat: &str, id: &str) -> Result<bool> {
        let db = lock(&self.db);
        let gone = db.execute(
            "UPDATE messages SET kind = 'deleted', quoted = '', quoted_id = '', raw = NULL, media = '', edited = 0,
                text = CASE WHEN from_me THEN 'You deleted this message' ELSE 'This message was deleted' END
             WHERE chat = ?1 AND id = ?2 AND kind != 'deleted'",
            params![chat, id],
        )? > 0;
        db.execute(
            "DELETE FROM reactions WHERE chat = ?1 AND message = ?2",
            params![chat, id],
        )?;
        if gone {
            db.execute(
                "UPDATE chats SET last_text = 'Message deleted' WHERE id = ?1
                 AND last_ts = (SELECT ts FROM messages WHERE chat = ?1 AND id = ?2)
                 AND last_ts >= COALESCE((SELECT MAX(ts) FROM messages WHERE chat = ?1), 0)",
                params![chat, id],
            )?;
        }
        Ok(gone)
    }

    pub(crate) fn set_seen(&self, chat: &str, id: &str) -> Result<bool> {
        let db = lock(&self.db);
        Ok(db.execute(
            "UPDATE messages SET status = ?3 WHERE chat = ?1 AND id = ?2 AND from_me = 0 AND status < ?3",
            params![chat, id, status::READ],
        )? > 0)
    }

    pub(crate) fn forget_before(&self, chat: &str, ts: i64) -> Result<Vec<String>> {
        let db = lock(&self.db);
        let mut query =
            db.prepare("SELECT media FROM messages WHERE chat = ?1 AND ts < ?2 AND media != ''")?;
        let files = query
            .query_map(params![chat, ts], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        db.execute(
            "DELETE FROM receipts WHERE chat = ?1 AND message IN (SELECT id FROM messages WHERE chat = ?1 AND ts < ?2)",
            params![chat, ts],
        )?;
        db.execute(
            "DELETE FROM messages WHERE chat = ?1 AND ts < ?2",
            params![chat, ts],
        )?;
        Ok(files)
    }

    pub(crate) fn delete_message(&self, chat: &str, id: &str) -> Result<bool> {
        let db = lock(&self.db);
        let gone = db.execute(
            "DELETE FROM messages WHERE chat = ?1 AND id = ?2",
            params![chat, id],
        )? > 0;
        db.execute(
            "DELETE FROM reactions WHERE chat = ?1 AND message = ?2",
            params![chat, id],
        )?;
        db.execute(
            "DELETE FROM reasked WHERE chat = ?1 AND message = ?2",
            params![chat, id],
        )?;
        if gone {
            db.execute(
                "UPDATE chats SET last_text = 'Message deleted' WHERE id = ?1
                 AND last_ts > COALESCE((SELECT MAX(ts) FROM messages WHERE chat = ?1), 0)",
                params![chat],
            )?;
        }
        Ok(gone)
    }

    pub(crate) fn retitle(&self, chat: &str, id: &str, kind: &str, text: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE messages SET kind = ?3, text = ?4, raw = NULL WHERE chat = ?1 AND id = ?2",
            params![chat, id, kind, text],
        )?;
        Ok(())
    }

    pub(crate) fn set_raw(&self, chat: &str, id: &str, raw: &[u8]) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE messages SET raw = ?3 WHERE chat = ?1 AND id = ?2",
            params![chat, id, raw],
        )?;
        Ok(())
    }

    pub(crate) fn set_media(&self, chat: &str, id: &str, path: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE messages SET media = ?3 WHERE chat = ?1 AND id = ?2",
            params![chat, id, path],
        )?;
        Ok(())
    }

    pub(crate) fn reask(&self, chat: &str, id: &str) -> Result<bool> {
        let db = lock(&self.db);
        let first = db.execute(
            "INSERT OR IGNORE INTO reasked (chat, message) VALUES (?1, ?2)",
            params![chat, id],
        )?;
        Ok(first > 0)
    }

    pub(crate) fn raw(&self, chat: &str, id: &str) -> Result<Option<(Option<Vec<u8>>, String)>> {
        let db = lock(&self.db);
        Ok(db
            .query_row(
                "SELECT raw, media FROM messages WHERE chat = ?1 AND id = ?2",
                params![chat, id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub(crate) fn unfetched(&self) -> Result<Vec<(String, String, Vec<u8>)>> {
        let db = lock(&self.db);
        let mut query =
            db.prepare("SELECT chat, id, raw FROM messages WHERE raw IS NOT NULL AND media = ''")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn kept_of_kind(&self, kind: &str) -> Result<Vec<(String, String, Vec<u8>)>> {
        let db = lock(&self.db);
        let mut query =
            db.prepare("SELECT chat, id, raw FROM messages WHERE kind = ?1 AND raw IS NOT NULL")?;
        let rows = query.query_map(params![kind], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn has_attachments(&self, chat: &str) -> Result<bool> {
        let db = lock(&self.db);
        Ok(db.query_row(
            "SELECT EXISTS (SELECT 1 FROM messages WHERE chat = ?1 AND kind = 'mail' \
             AND json_array_length(CAST(raw AS TEXT), '$.attachments') > 0)",
            params![chat],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn reread(&self, chat: &str, id: &str, text: &str, raw: &[u8]) -> Result<bool> {
        let db = lock(&self.db);
        let had = db.execute(
            "UPDATE messages SET text = ?3, raw = ?4 WHERE chat = ?1 AND id = ?2",
            params![chat, id, text, raw],
        )? > 0;
        if had {
            Self::last_from_newest(&db, chat)?;
        }
        Ok(had)
    }

    pub(crate) fn rewrite(&self, chat: &str, id: &str, rewrite: Rewrite<'_>) -> Result<bool> {
        let Rewrite { ts, text, raw } = rewrite;
        let db = lock(&self.db);
        Ok(db.execute(
            "UPDATE messages SET ts = ?3, text = ?4, raw = ?5 WHERE chat = ?1 AND id = ?2",
            params![chat, id, ts, text, raw],
        )? > 0)
    }

    pub(crate) fn keep_only(&self, chat: &str, keep: &[String]) -> Result<Vec<String>> {
        let db = lock(&self.db);
        let mut query = db.prepare("SELECT id FROM messages WHERE chat = ?1")?;
        let held: Vec<String> = query
            .query_map(params![chat], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let gone: Vec<String> = held.into_iter().filter(|id| !keep.contains(id)).collect();
        for id in &gone {
            db.execute(
                "DELETE FROM messages WHERE chat = ?1 AND id = ?2",
                params![chat, id],
            )?;
        }
        Ok(gone)
    }

    pub(crate) fn refresh_last(&self, chat: &str) -> Result<()> {
        let db = lock(&self.db);
        Self::last_from_newest(&db, chat)
    }

    fn last_from_newest(db: &Connection, chat: &str) -> Result<()> {
        let newest: Option<(String, String, String, bool, i64, String, String)> = db
            .query_row(
                "SELECT id, sender, sender_name, from_me, ts, kind, text FROM messages WHERE chat = ?1
                 ORDER BY ts DESC, id DESC LIMIT 1",
                params![chat],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?)),
            )
            .optional()?;
        let Some((id, sender, sender_name, from_me, ts, kind, text)) = newest else {
            return Ok(());
        };
        let is_group: bool = db
            .query_row(
                "SELECT is_group FROM chats WHERE id = ?1",
                params![chat],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(false);
        let message = Message {
            chat,
            id: &id,
            sender: &sender,
            sender_name: &sender_name,
            from_me,
            ts,
            kind: &kind,
            text: &text,
            quoted: "",
            quoted_id: "",
            status: status::SENT,
            raw: None,
        };
        let line = Self::last_line(db, message, is_group);
        db.execute(
            "UPDATE chats SET last_ts = ?2, last_text = ?3 WHERE id = ?1",
            params![chat, ts, line],
        )?;
        Ok(())
    }
}
