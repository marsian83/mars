use std::sync::atomic::Ordering;

use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::{Store, now_ms, preview};

impl Store {
    /// What the service says about a chat. `None` leaves a field as it is.
    #[allow(clippy::too_many_arguments)]
    pub fn describe_chat(
        &self,
        chat: &str,
        is_group: bool,
        name: Option<&str>,
        unread: Option<u32>,
        muted_until: Option<i64>,
        archived: Option<bool>,
    ) -> Result<()> {
        let db = self.db.lock().unwrap();
        Self::chat_exists(&db, chat, is_group)?;
        // Only a group's name lives on the chat.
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

    /// Pinned (when, s) or not (0).
    pub fn set_pinned(&self, chat: &str, is_group: bool, since: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET pinned = ?2 WHERE id = ?1",
            params![chat, since.max(0)],
        )?;
        Ok(())
    }

    /// Marked unread by hand, or not.
    pub fn set_marked(&self, chat: &str, is_group: bool, marked: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET marked = ?2 WHERE id = ?1",
            params![chat, marked],
        )?;
        Ok(())
    }

    /// Someone not among your contacts, or a bot (or no longer): never counted unread.
    /// Only a chat there is already (a group's members aren't made chats by it).
    pub fn set_stranger(&self, chat: &str, stranger: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET stranger = ?2 WHERE id = ?1",
            params![chat, stranger],
        )?;
        Ok(())
    }

    /// What kind of chat it is: "channel", "forum", ... (set_kind), or empty.
    pub fn kind(&self, chat: &str) -> String {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT kind FROM chats WHERE id = ?1",
            params![chat],
            |row| row.get(0),
        )
        .unwrap_or_default()
    }

    /// What kind of chat it is ("channel", "forum", ...), and whether you can write in it.
    pub fn set_kind(&self, chat: &str, kind: &str, readonly: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET kind = ?2, readonly = ?3 WHERE id = ?1",
            params![chat, kind, readonly],
        )?;
        Ok(())
    }

    /// A mail thread's own labels, by name.
    pub fn set_labels(&self, chat: &str, labels: &[String]) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET labels = ?2 WHERE id = ?1",
            params![chat, labels.join("\n")],
        )?;
        Ok(())
    }

    /// The text of a thread's unsent answer (empty: none); the chat is made if it isn't one yet.
    pub fn set_draft(&self, chat: &str, is_group: bool, draft: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET draft = ?2 WHERE id = ?1",
            params![chat, draft],
        )?;
        Ok(())
    }

    /// A chat's time and last line, for one with no messages to take them from (a mail
    /// that is only a draft so far).
    pub fn set_last(&self, chat: &str, ts: i64, line: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET last_ts = ?2, last_text = ?3 WHERE id = ?1",
            params![chat, ts, preview(line)],
        )?;
        Ok(())
    }

    /// Chats with something unread carrying `label` (one of a mail thread's `labels`).
    pub fn unread_labelled(&self, label: &str) -> u32 {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT COUNT(*) FROM chats WHERE unread > 0 AND instr(char(10) || labels || char(10), char(10) || ?1 || char(10)) > 0",
            params![label],
            |row| row.get(0),
        )
        .unwrap_or(0)
    }

    /// Moves everything kept under one id of a chat to another (the same person under
    /// their phone number and under their hidden id), keeping whichever has the newer line,
    /// and remembers that `from` is `into`'s other id.
    pub fn merge_chat(&self, from: &str, into: &str) -> Result<()> {
        if from == into {
            return Ok(());
        }
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT COUNT(*) FROM chats WHERE id = ?1",
            params![from],
            |row| row.get(0),
        )?;
        if exists {
            Self::chat_exists(&tx, into, false)?;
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

    /// Forgets a chat and its messages.
    pub fn delete_chat(&self, chat: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM messages WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM reactions WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM votes WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM pins WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM reasked WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM replies WHERE chat = ?1", params![chat])?;
        db.execute("DELETE FROM chats WHERE id = ?1", params![chat])?;
        Ok(())
    }

    pub fn set_read(&self, chat: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET unread = 0, marked = 0, mentioned = 0 WHERE id = ?1",
            params![chat],
        )?;
        Ok(())
    }

    /// A group's subject, if we have it.
    pub fn group_name(&self, chat: &str) -> Option<String> {
        let db = self.db.lock().unwrap();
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

    pub fn muted(&self, chat: &str) -> bool {
        let db = self.db.lock().unwrap();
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

    /// From now on, groups count as unread only when they name you, or are marked by hand.
    pub fn quiet_groups(&self) {
        self.quiet_groups.store(true, Ordering::Relaxed);
    }

    /// Chats with something unread, as WhatsApp counts them: neither muted nor archived,
    /// and with messages here to read. One that names you counts even muted.
    /// With `quiet_groups`, a group counts only when it names you or is marked by hand.
    pub fn unread(&self) -> u32 {
        let db = self.db.lock().unwrap();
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

    /// Something unread in `chat` names you or answers you.
    /// The chat's disappearing messages: they go after `seconds` (0: they stay).
    pub fn set_expiration(&self, chat: &str, is_group: bool, seconds: u32) -> Result<()> {
        let db = self.db.lock().unwrap();
        Self::chat_exists(&db, chat, is_group)?;
        db.execute(
            "UPDATE chats SET expiration = ?2 WHERE id = ?1",
            params![chat, seconds],
        )?;
        Ok(())
    }

    pub fn expiration(&self, chat: &str) -> u32 {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT expiration FROM chats WHERE id = ?1",
            params![chat],
            |row| row.get(0),
        )
        .unwrap_or(0)
    }

    pub fn set_mentioned(&self, chat: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET mentioned = 1 WHERE id = ?1",
            params![chat],
        )?;
        Ok(())
    }

    /// Something unread names you, or (no longer) nothing does: as the service counts it.
    pub fn set_mention(&self, chat: &str, mentioned: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET mentioned = ?2 WHERE id = ?1",
            params![chat, mentioned],
        )?;
        Ok(())
    }

    /// The one person a one-to-one chat is with, a chat's company and how many are in it.
    /// `None` leaves one as it is.
    pub fn set_details(
        &self,
        chat: &str,
        person: Option<&str>,
        org: Option<&str>,
        members: Option<u32>,
    ) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET person = COALESCE(?2, person), org = COALESCE(?3, org), members = COALESCE(?4, members)
             WHERE id = ?1",
            params![chat, person, org, members],
        )?;
        Ok(())
    }

    /// A group that counts every message it gets, even with `quiet_groups` (one whose
    /// notifications are for everything), or only those naming you again.
    pub fn set_loud(&self, chat: &str, loud: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE chats SET loud = ?2 WHERE id = ?1",
            params![chat, loud],
        )?;
        Ok(())
    }

    /// Every chat's id (those with no messages yet too).
    pub fn chat_ids(&self) -> Result<Vec<String>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare("SELECT id FROM chats")?;
        let rows = query.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Chats whose id ends with `suffix` ("@newsletter"), for dropping a kind we don't keep.
    pub fn chats_ending(&self, suffix: &str) -> Result<Vec<String>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare("SELECT id FROM chats WHERE id LIKE '%' || ?1")?;
        let rows = query.query_map(params![suffix], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
