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

    /// The id of the account's own chat with itself, as a phone number id.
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

    /// Something the service wants remembered about itself (whose account this is).
    pub fn meta(&self, key: &str) -> Option<String> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Forgets everything: another account is about to use this store.
    pub fn wipe(&self) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute_batch(
            "DELETE FROM messages; DELETE FROM reactions; DELETE FROM chats; DELETE FROM people; DELETE FROM meta;
             DELETE FROM addresses; DELETE FROM replies;",
        )?;
        Ok(())
    }
}
