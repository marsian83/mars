use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use super::names::title;
use super::{Chat, Store, fallback_name, now_ms};

// id, a group's subject, (saved, their own, number), ..., and what to sort a search by
const CHAT: &str = concat!(
    "SELECT c.id, c.name, ",
    known!("c.id"),
    ", c.is_group, c.unread, c.last_ts, c.last_text, (c.muted_until < 0 OR c.muted_until > ?1), c.archived,
        COALESCE(NULLIF(c.name, ''), NULLIF(p.name, ''), NULLIF(p.push_name, ''), c.id), c.pinned > 0, c.marked, c.mentioned, c.expiration, c.stranger, c.kind, c.readonly,
        c.labels, c.draft, c.person, c.org, c.members, c.loud
     FROM chats c LEFT JOIN people p ON p.id = c.id"
);

impl Store {
    /// Every chat, archived ones too, most recent first.
    pub fn every_chat(&self) -> Result<Vec<Chat>> {
        let db = self.db.lock().unwrap();
        let me = Self::me(&db);
        let sql = format!("{CHAT} WHERE c.last_ts > 0 ORDER BY c.last_ts DESC");
        let mut query = db.prepare_cached(&sql)?;
        let rows = query.query_map(params![now_ms()], |row| Self::chat_row(&db, row, &me))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The archived chats, most recent first (a mail thread that is only a draft isn't one:
    /// it lists among the drafts).
    pub fn archived(&self, limit: u32) -> Result<Vec<Chat>> {
        let db = self.db.lock().unwrap();
        let me = Self::me(&db);
        let sql = format!(
            "{CHAT} WHERE c.last_ts > 0 AND c.archived = 1 AND c.kind != 'mail-draft' ORDER BY c.last_ts DESC LIMIT ?2"
        );
        let mut query = db.prepare_cached(&sql)?;
        let rows = query.query_map(params![now_ms(), limit], |row| {
            Self::chat_row(&db, row, &me)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn chat_row(db: &Connection, row: &rusqlite::Row, me: &str) -> rusqlite::Result<Chat> {
        let id: String = row.get(0)?;
        let subject: String = row.get(1)?;
        let (saved, own, number): (String, String, String) =
            (row.get(2)?, row.get(3)?, row.get(4)?);
        let group: bool = row.get(5)?;
        let (name, about) = if group {
            (
                if subject.is_empty() {
                    fallback_name(&id)
                } else {
                    subject
                },
                String::new(),
            )
        } else {
            let is_me = !me.is_empty() && (number == me || id == me);
            let name = title(&saved, &own, &number, &id, false, is_me);
            // their own name beside a title that isn't it, as WhatsApp shows
            let about = if saved.is_empty()
                && !is_me
                && !own.trim().is_empty()
                && !name.contains(own.trim())
            {
                format!("~\u{202f}{}", own.trim())
            } else {
                String::new()
            };
            (name, about)
        };
        Ok(Chat {
            id,
            name,
            group,
            unread: row.get(6)?,
            ts: row.get(7)?,
            last: Self::with_names(db, &row.get::<_, String>(8)?, me, group).0,
            muted: row.get(9)?,
            archived: row.get(10)?,
            picture: String::new(),
            about,
            pinned: row.get(12)?,
            marked: row.get(13)?,
            mentioned: row.get(14)?,
            expiration: row.get(15)?,
            stranger: row.get(16)?,
            kind: row.get(17)?,
            readonly: row.get(18)?,
            labels: row
                .get::<_, String>(19)?
                .lines()
                .map(str::to_string)
                .collect(),
            draft: row.get(20)?,
            person: row.get(21)?,
            org: row.get(22)?,
            members: row.get(23)?,
            loud: row.get(24)?,
            ..Chat::default()
        })
    }

    pub fn chat(&self, chat: &str) -> Result<Option<Chat>> {
        let db = self.db.lock().unwrap();
        let me = Self::me(&db);
        let sql = format!("{CHAT} WHERE c.id = ?2");
        Ok(db
            .query_row(&sql, params![now_ms(), chat], |row| {
                Self::chat_row(&db, row, &me)
            })
            .optional()?)
    }

    /// Most recent first; archived chats are left out. With `search` (a part of a name,
    /// any case) it's everyone and every group by that name instead: archived chats too,
    /// and contacts and groups with no messages yet (time 0), to start one.
    pub fn chats(&self, limit: u32, search: &str) -> Result<Vec<Chat>> {
        let db = self.db.lock().unwrap();
        let search = search.trim();
        let me = Self::me(&db);
        if search.is_empty() {
            // pinned ones first, the last pinned at the top
            let sql = format!(
                "{CHAT} WHERE c.last_ts > 0 AND c.archived = 0 ORDER BY c.pinned DESC, c.last_ts DESC LIMIT ?2"
            );
            let mut query = db.prepare_cached(&sql)?;
            let rows = query.query_map(params![now_ms(), limit], |row| {
                Self::chat_row(&db, row, &me)
            })?;
            return Ok(rows.collect::<rusqlite::Result<_>>()?);
        }
        let pattern = format!(
            "%{}%",
            search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let sql = format!(
            "{CHAT} WHERE (c.last_ts > 0 OR c.is_group) AND
                (c.name LIKE ?3 ESCAPE '\\' OR p.name LIKE ?3 ESCAPE '\\' OR p.push_name LIKE ?3 ESCAPE '\\')
             UNION ALL
             SELECT p.id, '', {}, 0, 0, 0, '', 0, 0, p.name, 0, 0, 0, 0, 0, '', 0, '', '', '', '', 0, 0 FROM people p
             WHERE p.alias_of = '' AND p.name LIKE ?3 ESCAPE '\\'
                AND NOT EXISTS (SELECT 1 FROM chats c WHERE c.id = p.id AND c.last_ts > 0)
             ORDER BY 8 DESC, 12 COLLATE NOCASE LIMIT ?2",
            known!("p.id")
        );
        let mut query = db.prepare_cached(&sql)?;
        let rows = query.query_map(params![now_ms(), limit, pattern], |row| {
            Self::chat_row(&db, row, &me)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
