use anyhow::Result;
use rusqlite::params;

use super::Store;

impl Store {
    /// Someone mail went to or came from, at `ts` (s); `written` when it was yours to them.
    pub fn note_address(&self, address: &str, name: &str, written: bool, ts: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO addresses (address, name, written, last) VALUES (lower(?1), ?2, ?3, ?4)
             ON CONFLICT (address) DO UPDATE SET
                name = CASE WHEN excluded.name != '' THEN excluded.name ELSE addresses.name END,
                written = addresses.written + excluded.written,
                last = MAX(addresses.last, excluded.last)",
            params![address, name, u32::from(written), ts],
        )?;
        Ok(())
    }

    /// How many mails you sent each address, counted again from your sent mail as
    /// (address, name, mails, newest): the counts replace the ones noted one by one.
    pub fn set_written(&self, written: &[(String, String, u32, i64)]) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("UPDATE addresses SET written = 0", [])?;
        for (address, name, count, last) in written {
            tx.execute(
                "INSERT INTO addresses (address, name, written, last) VALUES (lower(?1), ?2, ?3, ?4)
                 ON CONFLICT (address) DO UPDATE SET
                    name = CASE WHEN addresses.name = '' THEN excluded.name ELSE addresses.name END,
                    written = excluded.written,
                    last = MAX(addresses.last, excluded.last)",
                params![address, name, count, last],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// (name, address) of those whose name or address holds `query` (any case), the ones
    /// written to most first, then the latest; never `me`.
    pub fn addresses(&self, query: &str, limit: u32, me: &str) -> Result<Vec<(String, String)>> {
        let db = self.db.lock().unwrap();
        let pattern = format!(
            "%{}%",
            query
                .trim()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let mut q = db.prepare_cached(
            "SELECT name, address FROM addresses WHERE address != lower(?3)
                AND (address LIKE ?1 ESCAPE '\\' OR name LIKE ?1 ESCAPE '\\')
             ORDER BY written DESC, last DESC LIMIT ?2",
        )?;
        let rows = q.query_map(params![pattern, limit, me], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
