use crate::lock::lock;
use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::names::{Names, title};
use super::{Receipt, Store, hex, now_ms, preview, status};

#[derive(Clone, Copy)]
pub(crate) struct Vote<'a> {
    pub(crate) voter: &'a str,
    pub(crate) options: &'a [Vec<u8>],
    pub(crate) ts: i64,
}

#[derive(Clone, Copy)]
pub(crate) struct ReceiptMark<'a> {
    pub(crate) who: &'a str,
    pub(crate) what: u32,
    pub(crate) ts: i64,
}

impl Store {
    pub(crate) fn set_reaction(
        &self,
        chat: &str,
        message: &str,
        sender: &str,
        emoji: &str,
    ) -> Result<bool> {
        let db = lock(&self.db);
        if emoji.is_empty() {
            db.execute(
                "DELETE FROM reactions WHERE chat = ?1 AND message = ?2 AND sender = ?3",
                params![chat, message, sender],
            )?;
        } else {
            db.execute(
                "INSERT INTO reactions (chat, message, sender, emoji) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (chat, message, sender) DO UPDATE SET emoji = excluded.emoji",
                params![chat, message, sender, emoji],
            )?;
        }
        Ok(db.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat = ?1 AND id = ?2",
            params![chat, message],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn own_reaction(&self, chat: &str, message: &str) -> Option<String> {
        let db = lock(&self.db);
        db.query_row(
            "SELECT emoji FROM reactions WHERE chat = ?1 AND message = ?2 AND sender = ''",
            params![chat, message],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub(crate) fn reactions_by(&self, chat: &str, message: &str) -> Result<Vec<(String, String)>> {
        let db = lock(&self.db);
        let mut query = db.prepare(
            "SELECT sender, emoji FROM reactions WHERE chat = ?1 AND message = ?2 ORDER BY sender <> '', sender",
        )?;
        let rows = query.query_map(params![chat, message], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn set_reactions(
        &self,
        chat: &str,
        message: &str,
        reactions: &[(String, String)],
    ) -> Result<bool> {
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        tx.execute(
            "DELETE FROM reactions WHERE chat = ?1 AND message = ?2",
            params![chat, message],
        )?;
        for (sender, emoji) in reactions {
            tx.execute(
                "INSERT OR REPLACE INTO reactions (chat, message, sender, emoji) VALUES (?1, ?2, ?3, ?4)",
                params![chat, message, sender, emoji],
            )?;
        }
        let have: bool = tx.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat = ?1 AND id = ?2",
            params![chat, message],
            |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(have)
    }

    pub(crate) fn set_starred(&self, chat: &str, id: &str, starred: bool) -> Result<bool> {
        let db = lock(&self.db);
        Ok(db.execute(
            "UPDATE messages SET starred = ?3 WHERE chat = ?1 AND id = ?2",
            params![chat, id, starred],
        )? > 0)
    }

    pub(crate) fn starred(&self, limit: u32) -> Result<Vec<(String, String)>> {
        let db = lock(&self.db);
        let mut q = db.prepare_cached(
            "SELECT chat, id FROM messages WHERE starred = 1 ORDER BY ts DESC LIMIT ?1",
        )?;
        let rows = q.query_map(params![limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn set_pin(&self, chat: &str, message: &str, until: i64, ts: i64) -> Result<()> {
        let db = lock(&self.db);
        if until <= 0 {
            db.execute(
                "DELETE FROM pins WHERE chat = ?1 AND message = ?2",
                params![chat, message],
            )?;
        } else {
            db.execute(
                "INSERT INTO pins (chat, message, until, ts) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (chat, message) DO UPDATE SET until = excluded.until, ts = excluded.ts",
                params![chat, message, until, ts],
            )?;
        }
        Ok(())
    }

    pub(crate) fn pins(&self, chat: &str) -> Result<Vec<(String, String)>> {
        let db = lock(&self.db);
        let now = now_ms() / 1000;
        let mut query = db.prepare_cached(
            "SELECT p.message, COALESCE(m.text, '') FROM pins p LEFT JOIN messages m ON m.chat = p.chat AND m.id = p.message
             WHERE p.chat = ?1 AND p.until > ?2 ORDER BY p.ts DESC",
        )?;
        let me = Self::me(&db);
        let group = chat.ends_with("@g.us");
        let rows = query.query_map(params![chat, now], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let rows: Vec<(String, String)> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .map(|(id, text)| (id, preview(&Self::with_names(&db, &text, &me, group).0)))
            .collect())
    }

    pub(crate) fn set_vote(&self, chat: &str, poll: &str, vote: Vote<'_>) -> Result<bool> {
        let Vote { voter, options, ts } = vote;
        let db = lock(&self.db);
        let options: Vec<String> = options.iter().map(|hash| hex(hash)).collect();
        db.execute(
            "INSERT INTO votes (chat, poll, voter, options, ts) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (chat, poll, voter) DO UPDATE SET options = excluded.options, ts = excluded.ts
             WHERE excluded.ts >= votes.ts",
            params![chat, poll, voter, options.join(","), ts],
        )?;
        Ok(db.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat = ?1 AND id = ?2",
            params![chat, poll],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn votes(
        &self,
        chat: &str,
        poll: &str,
    ) -> Result<Vec<(String, String, Vec<String>)>> {
        let db = lock(&self.db);
        let sql = concat!(
            "SELECT v.voter, v.options, ",
            known!("v.voter"),
            " FROM votes v WHERE v.chat = ?1 AND v.poll = ?2 ORDER BY v.ts DESC"
        );
        let mut query = db.prepare_cached(sql)?;
        let rows = query.query_map(params![chat, poll], |row| {
            let (voter, options): (String, String) = (row.get(0)?, row.get(1)?);
            let names = Names {
                saved: row.get(2)?,
                own: row.get(3)?,
                number: row.get(4)?,
            };
            let name = if voter.is_empty() {
                "You".to_string()
            } else {
                title(&names, &voter, true, false)
            };
            let options = options
                .split(',')
                .filter(|o| !o.is_empty())
                .map(str::to_string)
                .collect();
            Ok((voter, name, options))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn add_receipt(
        &self,
        chat: &str,
        message: &str,
        mark: ReceiptMark<'_>,
    ) -> Result<()> {
        let ReceiptMark { who, what, ts } = mark;
        let (delivered, read, played) = match what {
            status::PLAYED => (ts, ts, ts),
            status::READ => (ts, ts, 0),
            _ => (ts, 0, 0),
        };
        let db = lock(&self.db);
        db.execute(
            "INSERT INTO receipts (chat, message, who, delivered, read, played) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (chat, message, who) DO UPDATE SET
                delivered = CASE WHEN receipts.delivered = 0 THEN excluded.delivered ELSE receipts.delivered END,
                read = CASE WHEN receipts.read = 0 THEN excluded.read ELSE receipts.read END,
                played = CASE WHEN receipts.played = 0 THEN excluded.played ELSE receipts.played END",
            params![chat, message, who, delivered, read, played],
        )?;
        Ok(())
    }

    pub(crate) fn receipts(&self, chat: &str, message: &str) -> Result<Vec<Receipt>> {
        let db = lock(&self.db);
        let sql = concat!(
            "SELECT r.who, r.delivered, r.read, r.played, ",
            known!("r.who"),
            " FROM receipts r WHERE r.chat = ?1 AND r.message = ?2 ORDER BY r.read DESC, r.delivered DESC"
        );
        let mut query = db.prepare_cached(sql)?;
        let rows = query.query_map(params![chat, message], |row| {
            let who: String = row.get(0)?;
            let names = Names {
                saved: row.get(4)?,
                own: row.get(5)?,
                number: row.get(6)?,
            };
            Ok((
                who.clone(),
                title(&names, &who, true, false),
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn readers(&self, chat: &str, message: &str) -> Result<usize> {
        let db = lock(&self.db);
        let count: i64 = db.query_row(
            "SELECT COUNT(*) FROM receipts WHERE chat = ?1 AND message = ?2 AND read > 0",
            params![chat, message],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }
}
