use crate::lock::lock;
use std::sync::atomic::Ordering;

use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, params};

use super::{Store, now_ms, preview};

const UNARCHIVES: &str = "unarchives";

#[derive(Clone, Copy, Default)]
pub(crate) struct ChatFacts<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) unread: Option<u32>,
    pub(crate) muted_until: Option<i64>,
    pub(crate) archived: Option<bool>,
}

impl<'a> ChatFacts<'a> {
    pub(crate) fn named(name: Option<&'a str>) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }

    pub(crate) fn unread(unread: u32) -> Self {
        Self {
            unread: Some(unread),
            ..Self::default()
        }
    }

    pub(crate) fn muted_until(until: i64) -> Self {
        Self {
            muted_until: Some(until),
            ..Self::default()
        }
    }

    pub(crate) fn archived(archived: bool) -> Self {
        Self {
            archived: Some(archived),
            ..Self::default()
        }
    }
}

impl Store {
    pub(crate) fn describe_chat(
        &self,
        chat: &str,
        is_group: bool,
        facts: ChatFacts<'_>,
    ) -> Result<()> {
        let ChatFacts {
            name,
            unread,
            muted_until,
            archived,
        } = facts;
        let db = lock(&self.db);
        Self::chat_exists(&db, chat, is_group)?;
        let name = if is_group { name } else { None };
        db.execute(
            "UPDATE chats SET
                name = COALESCE(NULLIF(?2, ''), name),
                unread = COALESCE(?3, unread),
                muted_until = COALESCE(?4, muted_until),
                archived = COALESCE(?5, archived)
             WHERE id = ?1",
            params![chat, name, unread, muted_until, archived],
        )?;
        Ok(())
    }

    pub(crate) fn set_pinned(&self, chat: &str, is_group: bool, since: i64) -> Result<()> {
        let db = lock(&self.db);
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET pinned = ?2 WHERE id = ?1",
            params![chat, since.max(0)],
        )?;
        Ok(())
    }

    pub(crate) fn set_marked(&self, chat: &str, is_group: bool, marked: bool) -> Result<()> {
        let db = lock(&self.db);
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET marked = ?2 WHERE id = ?1",
            params![chat, marked],
        )?;
        Ok(())
    }

    pub(crate) fn set_stranger(&self, chat: &str, stranger: bool) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET stranger = ?2 WHERE id = ?1",
            params![chat, stranger],
        )?;
        Ok(())
    }

    pub(crate) fn kind(&self, chat: &str) -> String {
        let db = lock(&self.db);
        db.query_row(
            "SELECT kind FROM chats WHERE id = ?1",
            params![chat],
            |row| row.get(0),
        )
        .unwrap_or_default()
    }

    pub(crate) fn set_kind(&self, chat: &str, kind: &str, readonly: bool) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET kind = ?2, readonly = ?3 WHERE id = ?1",
            params![chat, kind, readonly],
        )?;
        Ok(())
    }

    pub(crate) fn set_labels(&self, chat: &str, labels: &[String]) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET labels = ?2 WHERE id = ?1",
            params![chat, labels.join("\n")],
        )?;
        Ok(())
    }

    pub(crate) fn set_draft(&self, chat: &str, is_group: bool, draft: &str) -> Result<()> {
        let db = lock(&self.db);
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET draft = ?2 WHERE id = ?1",
            params![chat, draft],
        )?;
        Ok(())
    }

    pub(crate) fn set_last(&self, chat: &str, ts: i64, line: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET last_ts = ?2, last_text = ?3 WHERE id = ?1",
            params![chat, ts, preview(line)],
        )?;
        Ok(())
    }

    pub(crate) fn unread_labelled(&self, label: &str) -> u32 {
        let db = lock(&self.db);
        db.query_row(
            "SELECT COUNT(*) FROM chats WHERE unread > 0 AND instr(char(10) || labels || char(10), char(10) || ?1 || char(10)) > 0",
            params![label],
            |row| row.get(0),
        )
        .unwrap_or(0)
    }

    pub(crate) fn merge_chat(&self, from: &str, into: &str) -> Result<()> {
        if from == into {
            return Ok(());
        }
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT COUNT(*) FROM chats WHERE id = ?1",
            params![from],
            |row| row.get(0),
        )?;
        if exists {
            Self::absorb_chat(&tx, from, into)?;
        }
        tx.execute(
            "INSERT INTO people (id, name, push_name) SELECT ?2, name, push_name FROM people WHERE id = ?1
             ON CONFLICT (id) DO UPDATE SET
                name = COALESCE(NULLIF(people.name, ''), excluded.name),
                push_name = COALESCE(NULLIF(people.push_name, ''), excluded.push_name)",
            params![from, into],
        )?;
        tx.execute(
            "UPDATE people SET alias_of = ?2 WHERE id = ?1",
            params![from, into],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn absorb_chat(tx: &Transaction, from: &str, into: &str) -> Result<()> {
        Self::chat_exists(tx, into, false)?;
        tx.execute(
            "UPDATE OR IGNORE messages SET chat = ?2 WHERE chat = ?1",
            params![from, into],
        )?;
        tx.execute("DELETE FROM messages WHERE chat = ?1", params![from])?;
        tx.execute(
            "UPDATE OR IGNORE reactions SET chat = ?2 WHERE chat = ?1",
            params![from, into],
        )?;
        tx.execute("DELETE FROM reactions WHERE chat = ?1", params![from])?;
        tx.execute(
            "UPDATE OR IGNORE votes SET chat = ?2 WHERE chat = ?1",
            params![from, into],
        )?;
        tx.execute(
            "UPDATE OR IGNORE pins SET chat = ?2 WHERE chat = ?1",
            params![from, into],
        )?;
        tx.execute("DELETE FROM pins WHERE chat = ?1", params![from])?;
        tx.execute("DELETE FROM votes WHERE chat = ?1", params![from])?;
        tx.execute(
            "UPDATE OR IGNORE reasked SET chat = ?2 WHERE chat = ?1",
            params![from, into],
        )?;
        tx.execute("DELETE FROM reasked WHERE chat = ?1", params![from])?;
        Self::absorb_receipts(tx, from, into)?;
        tx.execute(
            "UPDATE chats SET
                unread = unread + (SELECT unread FROM chats WHERE id = ?1),
                last_text = CASE WHEN last_ts >= (SELECT last_ts FROM chats WHERE id = ?1) THEN last_text
                            ELSE (SELECT last_text FROM chats WHERE id = ?1) END,
                last_ts = MAX(last_ts, (SELECT last_ts FROM chats WHERE id = ?1)),
                muted_until = CASE WHEN muted_until != 0 THEN muted_until
                              ELSE (SELECT muted_until FROM chats WHERE id = ?1) END,
                archived = MAX(archived, (SELECT archived FROM chats WHERE id = ?1)),
                expiration = CASE WHEN expiration != 0 THEN expiration
                             ELSE (SELECT expiration FROM chats WHERE id = ?1) END
             WHERE id = ?2",
            params![from, into],
        )?;
        tx.execute("DELETE FROM chats WHERE id = ?1", params![from])?;
        Ok(())
    }

    fn absorb_receipts(tx: &Transaction, from: &str, into: &str) -> Result<()> {
        tx.execute(
            "INSERT INTO receipts (chat, message, who, delivered, read, played)
             SELECT ?2, message, CASE who WHEN ?1 THEN ?2 ELSE who END, delivered, read, played FROM receipts WHERE chat = ?1
             ON CONFLICT (chat, message, who) DO UPDATE SET
                delivered = COALESCE(MIN(NULLIF(receipts.delivered, 0), NULLIF(excluded.delivered, 0)), receipts.delivered + excluded.delivered),
                read = COALESCE(MIN(NULLIF(receipts.read, 0), NULLIF(excluded.read, 0)), receipts.read + excluded.read),
                played = COALESCE(MIN(NULLIF(receipts.played, 0), NULLIF(excluded.played, 0)), receipts.played + excluded.played)",
            params![from, into],
        )?;
        tx.execute("DELETE FROM receipts WHERE chat = ?1", params![from])?;
        Ok(())
    }

    pub(crate) fn delete_chat(&self, chat: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute("DELETE FROM messages WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM reactions WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM votes WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM pins WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM reasked WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM receipts WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM replies WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM chats WHERE id = ?1", params![chat])?;
        Ok(())
    }

    pub(crate) fn set_read(&self, chat: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET unread = 0, marked = 0, mentioned = 0 WHERE id = ?1",
            params![chat],
        )?;
        Ok(())
    }

    pub(crate) fn group_name(&self, chat: &str) -> Option<String> {
        let db = lock(&self.db);
        db.query_row(
            "SELECT NULLIF(name, '') FROM chats WHERE id = ?1",
            params![chat],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
        .flatten()
    }

    pub(crate) fn muted(&self, chat: &str) -> bool {
        let db = lock(&self.db);
        db.query_row(
            "SELECT muted_until < 0 OR muted_until > ?2 FROM chats WHERE id = ?1",
            params![chat, now_ms()],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
        .unwrap_or(false)
    }

    pub(crate) fn is_archived(&self, chat: &str) -> bool {
        let db = lock(&self.db);
        db.query_row(
            "SELECT archived FROM chats WHERE id = ?1",
            params![chat],
            |row| row.get(0),
        )
        .unwrap_or(false)
    }

    pub(crate) fn set_unarchives(&self, unarchives: bool) -> Result<()> {
        self.set_meta(UNARCHIVES, if unarchives { "1" } else { "0" })
    }

    pub(crate) fn unarchive_for_message(&self, chat: &str) -> Result<bool> {
        if self.meta(UNARCHIVES).as_deref() != Some("1") {
            return Ok(false);
        }
        let db = lock(&self.db);
        let left = db.execute(
            "UPDATE chats SET archived = 0 WHERE id = ?1 AND archived = 1",
            params![chat],
        )?;
        Ok(left > 0)
    }

    pub(crate) fn quiet_groups(&self) {
        self.quiet_groups.store(true, Ordering::Relaxed);
    }

    pub(crate) fn unread(&self) -> u32 {
        let db = lock(&self.db);
        db.query_row(
            "SELECT COUNT(*) FROM chats
             WHERE (unread > 0 OR marked) AND last_ts > 0 AND archived = 0
                AND (mentioned OR NOT (muted_until < 0 OR muted_until > ?1))
                AND (NOT ?2 OR NOT is_group OR mentioned OR marked OR loud)
                AND (NOT stranger OR mentioned OR marked)",
            params![now_ms(), self.quiet_groups.load(Ordering::Relaxed)],
            |row| row.get(0),
        )
        .unwrap_or(0)
    }

    pub(crate) fn set_expiration(&self, chat: &str, is_group: bool, seconds: u32) -> Result<()> {
        let db = lock(&self.db);
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET expiration = ?2 WHERE id = ?1",
            params![chat, seconds],
        )?;
        Ok(())
    }

    pub(crate) fn expiration(&self, chat: &str) -> u32 {
        let db = lock(&self.db);
        db.query_row(
            "SELECT expiration FROM chats WHERE id = ?1",
            params![chat],
            |row| row.get(0),
        )
        .unwrap_or(0)
    }

    pub(crate) fn set_mentioned(&self, chat: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET mentioned = 1 WHERE id = ?1",
            params![chat],
        )?;
        Ok(())
    }

    pub(crate) fn set_mention(&self, chat: &str, mentioned: bool) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET mentioned = ?2 WHERE id = ?1",
            params![chat, mentioned],
        )?;
        Ok(())
    }

    pub(crate) fn set_details(
        &self,
        chat: &str,
        person: Option<&str>,
        org: Option<&str>,
        members: Option<u32>,
    ) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET person = COALESCE(?2, person), org = COALESCE(?3, org), members = COALESCE(?4, members)
             WHERE id = ?1",
            params![chat, person, org, members],
        )?;
        Ok(())
    }

    pub(crate) fn set_loud(&self, chat: &str, loud: bool) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "UPDATE chats SET loud = ?2 WHERE id = ?1",
            params![chat, loud],
        )?;
        Ok(())
    }

    pub(crate) fn chat_ids(&self) -> Result<Vec<String>> {
        let db = lock(&self.db);
        let mut query = db.prepare("SELECT id FROM chats")?;
        let rows = query.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn chats_ending(&self, suffix: &str) -> Result<Vec<String>> {
        let db = lock(&self.db);
        let mut query = db.prepare("SELECT id FROM chats WHERE id LIKE '%' || ?1")?;
        let rows = query.query_map(params![suffix], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
