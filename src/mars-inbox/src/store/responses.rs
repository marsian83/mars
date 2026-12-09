use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::names::title;
use super::{Receipt, Store, hex, now_ms, preview, status};

impl Store {
    /// `sender` ('' for us) answered a message with `emoji`, or took that back (empty).
    /// True if the message is one we hold.
    pub fn set_reaction(
        &self,
        chat: &str,
        message: &str,
        sender: &str,
        emoji: &str,
    ) -> Result<bool> {
        let db = self.db.lock().unwrap();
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

    /// The emoji we answered a message with, if we did (our row: sender '').
    pub fn own_reaction(&self, chat: &str, message: &str) -> Option<String> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT emoji FROM reactions WHERE chat = ?1 AND message = ?2 AND sender = ''",
            params![chat, message],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    /// A message's reactions as (sender, emoji), ours first: for a service that keeps who
    /// sent each.
    pub fn reactions_by(&self, chat: &str, message: &str) -> Result<Vec<(String, String)>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare(
            "SELECT sender, emoji FROM reactions WHERE chat = ?1 AND message = ?2 ORDER BY sender <> '', sender",
        )?;
        let rows = query.query_map(params![chat, message], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// All of a message's reactions at once, as (sender, emoji), for a service that tells
    /// them as a whole (Telegram: counts, and who only in small chats). True if we have it.
    pub fn set_reactions(
        &self,
        chat: &str,
        message: &str,
        reactions: &[(String, String)],
    ) -> Result<bool> {
        let mut db = self.db.lock().unwrap();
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

    /// A message starred, or not any more. True if we have it.
    pub fn set_starred(&self, chat: &str, id: &str, starred: bool) -> Result<bool> {
        let db = self.db.lock().unwrap();
        Ok(db.execute(
            "UPDATE messages SET starred = ?3 WHERE chat = ?1 AND id = ?2",
            params![chat, id, starred],
        )? > 0)
    }

    /// The starred messages, the newest first: (chat, id).
    pub fn starred(&self, limit: u32) -> Result<Vec<(String, String)>> {
        let db = self.db.lock().unwrap();
        let mut q = db.prepare_cached(
            "SELECT chat, id FROM messages WHERE starred = 1 ORDER BY ts DESC LIMIT ?1",
        )?;
        let rows = q.query_map(params![limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A message pinned in its chat until `until` (s), or (until 0) no longer.
    pub fn set_pin(&self, chat: &str, message: &str, until: i64, ts: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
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

    /// The messages pinned in a chat now, the latest pinned first: (id, its line).
    pub fn pins(&self, chat: &str) -> Result<Vec<(String, String)>> {
        let db = self.db.lock().unwrap();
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

    /// Someone's choice in a poll (`voter` '' for ours; `options` the chosen options' hashes,
    /// none: they took their vote back), unless a later one of theirs is kept already. True
    /// if we have the poll.
    pub fn set_vote(
        &self,
        chat: &str,
        poll: &str,
        voter: &str,
        options: &[Vec<u8>],
        ts: i64,
    ) -> Result<bool> {
        let db = self.db.lock().unwrap();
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

    /// Each vote in a poll, the newest first: (voter, '' for ours; the voter's name; the chosen
    /// options' hashes, hex).
    pub fn votes(&self, chat: &str, poll: &str) -> Result<Vec<(String, String, Vec<String>)>> {
        let db = self.db.lock().unwrap();
        let sql = concat!(
            "SELECT v.voter, v.options, ",
            known!("v.voter"),
            " FROM votes v WHERE v.chat = ?1 AND v.poll = ?2 ORDER BY v.ts DESC"
        );
        let mut query = db.prepare_cached(sql)?;
        let rows = query.query_map(params![chat, poll], |row| {
            let (voter, options): (String, String) = (row.get(0)?, row.get(1)?);
            let (saved, own, number): (String, String, String) =
                (row.get(2)?, row.get(3)?, row.get(4)?);
            let name = if voter.is_empty() {
                "You".to_string()
            } else {
                title(&saved, &own, &number, &voter, true, false)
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

    /// `who` got one of our messages (status::DELIVERED), read it (READ) or played it
    /// (PLAYED) at `ts` (s). Reading is getting it too; the first time of each is kept.
    pub fn add_receipt(
        &self,
        chat: &str,
        message: &str,
        who: &str,
        what: u32,
        ts: i64,
    ) -> Result<()> {
        let (delivered, read, played) = match what {
            status::PLAYED => (ts, ts, ts),
            status::READ => (ts, ts, 0),
            _ => (ts, 0, 0),
        };
        let db = self.db.lock().unwrap();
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

    /// Who got one of our messages: (id, name, delivered, read, played; s, 0 not yet), the
    /// latest readers first.
    pub fn receipts(&self, chat: &str, message: &str) -> Result<Vec<Receipt>> {
        let db = self.db.lock().unwrap();
        let sql = concat!(
            "SELECT r.who, r.delivered, r.read, r.played, ",
            known!("r.who"),
            " FROM receipts r WHERE r.chat = ?1 AND r.message = ?2 ORDER BY r.read DESC, r.delivered DESC"
        );
        let mut query = db.prepare_cached(sql)?;
        let rows = query.query_map(params![chat, message], |row| {
            let who: String = row.get(0)?;
            let (saved, own, number): (String, String, String) =
                (row.get(4)?, row.get(5)?, row.get(6)?);
            Ok((
                who.clone(),
                title(&saved, &own, &number, &who, true, false),
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many have read one of our messages.
    pub fn readers(&self, chat: &str, message: &str) -> Result<usize> {
        let db = self.db.lock().unwrap();
        let n: i64 = db.query_row(
            "SELECT COUNT(*) FROM receipts WHERE chat = ?1 AND message = ?2 AND read > 0",
            params![chat, message],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }
}
