use crate::lock::lock;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use super::Store;

impl Store {
    pub(super) fn meta_in(db: &Connection, key: &str) -> Option<String> {
        db.query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub(super) fn me(db: &Connection) -> String {
        let account: Option<String> = db
            .query_row("SELECT value FROM meta WHERE key = 'account'", [], |row| {
                row.get(0)
            })
            .optional()
            .ok()
            .flatten();
        account.map_or_else(String::new, |account| {
            format!("{}@s.whatsapp.net", account.trim_start_matches('+'))
        })
    }

    pub(crate) fn meta(&self, key: &str) -> Option<String> {
        let db = lock(&self.db);
        db.query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub(crate) fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub(crate) fn forget_meta(&self, key: &str) -> Result<()> {
        let db = lock(&self.db);
        db.execute("DELETE FROM meta WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub(crate) fn wipe(&self) -> Result<()> {
        let db = lock(&self.db);
        db.execute_batch(
            "DELETE FROM messages; DELETE FROM reactions; DELETE FROM chats; DELETE FROM people; DELETE FROM meta;
             DELETE FROM addresses; DELETE FROM replies; DELETE FROM pins; DELETE FROM votes;
             DELETE FROM receipts; DELETE FROM reasked;",
        )?;
        Ok(())
    }
}
