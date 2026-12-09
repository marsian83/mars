use crate::lock::lock;
use anyhow::Result;
use rusqlite::params;

use super::Store;

impl Store {
    pub(crate) fn note_address(
        &self,
        address: &str,
        name: &str,
        written: bool,
        ts: i64,
    ) -> Result<()> {
        let db = lock(&self.db);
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

    pub(crate) fn set_written(&self, written: &[(String, String, u32, i64)]) -> Result<()> {
        let mut db = lock(&self.db);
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

    pub(crate) fn addresses(
        &self,
        query: &str,
        limit: u32,
        me: &str,
    ) -> Result<Vec<(String, String)>> {
        let db = lock(&self.db);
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
