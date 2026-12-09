use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use rusqlite::{Connection, params};

use super::Store;

const VERSION: i32 = 15;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS chats (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL DEFAULT '',  -- a group's subject; a person's name is in people
    is_group    INTEGER NOT NULL DEFAULT 0,
    unread      INTEGER NOT NULL DEFAULT 0,
    last_ts     INTEGER NOT NULL DEFAULT 0,
    last_text   TEXT NOT NULL DEFAULT '',
    muted_until INTEGER NOT NULL DEFAULT 0, -- ms; 0 not muted, -1 until unmuted
    archived    INTEGER NOT NULL DEFAULT 0,
    pinned      INTEGER NOT NULL DEFAULT 0, -- when it was pinned (s); 0 not pinned
    marked      INTEGER NOT NULL DEFAULT 0, -- marked unread by hand
    mentioned   INTEGER NOT NULL DEFAULT 0, -- something unread names you or answers you
    stranger    INTEGER NOT NULL DEFAULT 0, -- not among your contacts, or a bot: never counted
    kind        TEXT NOT NULL DEFAULT '',   -- group, channel, forum, bot (where the service tells)
    readonly    INTEGER NOT NULL DEFAULT 0, -- you can't write here
    expiration  INTEGER NOT NULL DEFAULT 0, -- disappearing messages: they go after this long (s); 0 off
    labels      TEXT NOT NULL DEFAULT '',   -- a mail thread's own labels, one per line
    draft       TEXT NOT NULL DEFAULT '',   -- a mail thread's unsent answer
    person      TEXT NOT NULL DEFAULT '',   -- the one person a one-to-one chat is with, where that isn't its id
    org         TEXT NOT NULL DEFAULT '',   -- a shared chat's or an outside person's company
    members     INTEGER NOT NULL DEFAULT 0, -- how many are in a channel
    loud        INTEGER NOT NULL DEFAULT 0  -- a group that counts every message, even with quiet groups
);
CREATE TABLE IF NOT EXISTS people (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL DEFAULT '',  -- from the address book
    push_name   TEXT NOT NULL DEFAULT '',  -- what they call themselves
    alias_of    TEXT NOT NULL DEFAULT ''   -- the id this person is kept under, when this is their other one
);
CREATE TABLE IF NOT EXISTS messages (
    chat        TEXT NOT NULL,
    id          TEXT NOT NULL,
    sender      TEXT NOT NULL,
    sender_name TEXT NOT NULL,
    from_me     INTEGER NOT NULL,
    ts          INTEGER NOT NULL,
    kind        TEXT NOT NULL,
    text        TEXT NOT NULL,
    quoted      TEXT NOT NULL DEFAULT '',
    quoted_id   TEXT NOT NULL DEFAULT '',
    status      INTEGER NOT NULL DEFAULT 1,
    raw         BLOB,
    media       TEXT NOT NULL DEFAULT '',
    edited      INTEGER NOT NULL DEFAULT 0,
    starred     INTEGER NOT NULL DEFAULT 0,
    parent      TEXT NOT NULL DEFAULT '',   -- the message whose replies this one is among
    in_chat     INTEGER NOT NULL DEFAULT 0, -- a reply sent to the chat too
    PRIMARY KEY (chat, id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS messages_by_time ON messages (chat, ts);
-- each message's replies, as the service tells them
CREATE TABLE IF NOT EXISTS replies (
    chat        TEXT NOT NULL,
    parent      TEXT NOT NULL,
    count       INTEGER NOT NULL DEFAULT 0,
    last_ts     INTEGER NOT NULL DEFAULT 0,  -- the last reply's time (s)
    repliers    TEXT NOT NULL DEFAULT '',    -- ids, the newest first, one per line, at most 5
    following   INTEGER NOT NULL DEFAULT 0,
    unread      INTEGER NOT NULL DEFAULT 0,
    mentioned   INTEGER NOT NULL DEFAULT 0,  -- an unread one names you
    read_ts     TEXT NOT NULL DEFAULT '',    -- the service's mark of how far they were read
    PRIMARY KEY (chat, parent)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS reactions (
    chat        TEXT NOT NULL,
    message     TEXT NOT NULL,
    sender      TEXT NOT NULL,             -- '' for ours
    emoji       TEXT NOT NULL,
    PRIMARY KEY (chat, message, sender)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS pins (
    chat        TEXT NOT NULL,
    message     TEXT NOT NULL,
    until       INTEGER NOT NULL,          -- when the pin runs out (s)
    ts          INTEGER NOT NULL,          -- when it was pinned (s): the latest shows first
    PRIMARY KEY (chat, message)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS votes (
    chat        TEXT NOT NULL,
    poll        TEXT NOT NULL,
    voter       TEXT NOT NULL,             -- '' for ours
    options     TEXT NOT NULL,             -- what they chose: the options' hashes, hex, comma-separated
    ts          INTEGER NOT NULL,          -- when they chose it (ms): an older vote never replaces a newer
    PRIMARY KEY (chat, poll, voter)
) WITHOUT ROWID;
-- who got one of our messages and when: each person's own receipts (message info)
CREATE TABLE IF NOT EXISTS receipts (
    chat        TEXT NOT NULL,
    message     TEXT NOT NULL,
    who         TEXT NOT NULL,
    delivered   INTEGER NOT NULL DEFAULT 0,  -- s, 0 not yet
    read        INTEGER NOT NULL DEFAULT 0,
    played      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (chat, message, who)
) WITHOUT ROWID;
-- whom mail went to and came from, to suggest as you write an address
CREATE TABLE IF NOT EXISTS addresses (
    address     TEXT PRIMARY KEY,          -- lowercase
    name        TEXT NOT NULL DEFAULT '',
    written     INTEGER NOT NULL DEFAULT 0, -- mails you sent them
    last        INTEGER NOT NULL DEFAULT 0  -- the newest mail to or from them (s)
) WITHOUT ROWID;
-- messages whose file the sender's phone was asked to upload again (unasked: once each)
CREATE TABLE IF NOT EXISTS reasked (
    chat        TEXT NOT NULL,
    message     TEXT NOT NULL,
    PRIMARY KEY (chat, message)
) WITHOUT ROWID;
";

/// From the first store, which kept a person's names on their chat and no status or media.
const FROM_1: &str = "
INSERT OR IGNORE INTO people (id, name, push_name) SELECT id, name, push_name FROM chats WHERE is_group = 0;
UPDATE chats SET name = '' WHERE is_group = 0;
ALTER TABLE chats DROP COLUMN push_name;
ALTER TABLE messages ADD COLUMN quoted TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN status INTEGER NOT NULL DEFAULT 1;
ALTER TABLE messages ADD COLUMN raw BLOB;
ALTER TABLE messages ADD COLUMN media TEXT NOT NULL DEFAULT '';
";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(db)
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        let version: i32 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let has_chats: bool = db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'chats'",
            [],
            |row| row.get(0),
        )?;
        db.execute_batch(SCHEMA)?;
        if has_chats && version < 2 {
            db.execute_batch(FROM_1)?;
        }
        if has_chats && version < 3 {
            // (a store carried over from the first version has just made `people`, whole)
            let has_alias: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('people') WHERE name = 'alias_of'",
                [],
                |row| row.get(0),
            )?;
            if !has_alias {
                db.execute_batch(
                    "ALTER TABLE people ADD COLUMN alias_of TEXT NOT NULL DEFAULT ''",
                )?;
            }
            // Which of a person's two ids is the other's alias comes with the contacts: ask again.
            db.execute_batch(
                "DELETE FROM meta WHERE key = 'synced';
                 DELETE FROM people WHERE id LIKE '%@newsletter';
                 UPDATE messages SET sender = substr(sender, 1, instr(sender, ':') - 1) || substr(sender, instr(sender, '@'))
                    WHERE instr(sender, ':') > 0 AND instr(sender, ':') < instr(sender, '@');",
            )?;
        }
        if has_chats && version < 4 {
            let has_edited: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('messages') WHERE name = 'edited'",
                [],
                |row| row.get(0),
            )?;
            if !has_edited {
                db.execute_batch(
                    "ALTER TABLE messages ADD COLUMN edited INTEGER NOT NULL DEFAULT 0",
                )?;
            }
        }
        if has_chats && version < 5 {
            for (column, sql) in [
                (
                    "pinned",
                    "ALTER TABLE chats ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                ),
                (
                    "marked",
                    "ALTER TABLE chats ADD COLUMN marked INTEGER NOT NULL DEFAULT 0",
                ),
            ] {
                let has: bool = db.query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('chats') WHERE name = ?1",
                    params![column],
                    |row| row.get(0),
                )?;
                if !has {
                    db.execute_batch(sql)?;
                }
            }
            // Pins come with the chat settings: ask for them again.
            db.execute_batch("DELETE FROM meta WHERE key = 'synced'")?;
        }
        if has_chats && version < 6 {
            let has: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('chats') WHERE name = 'mentioned'",
                [],
                |row| row.get(0),
            )?;
            if !has {
                db.execute_batch(
                    "ALTER TABLE chats ADD COLUMN mentioned INTEGER NOT NULL DEFAULT 0",
                )?;
            }
        }
        if has_chats && version < 7 {
            let has: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('chats') WHERE name = 'expiration'",
                [],
                |row| row.get(0),
            )?;
            if !has {
                db.execute_batch(
                    "ALTER TABLE chats ADD COLUMN expiration INTEGER NOT NULL DEFAULT 0",
                )?;
            }
        }
        if has_chats && version < 8 {
            let has: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('messages') WHERE name = 'starred'",
                [],
                |row| row.get(0),
            )?;
            if !has {
                db.execute_batch(
                    "ALTER TABLE messages ADD COLUMN starred INTEGER NOT NULL DEFAULT 0",
                )?;
            }
        }
        if has_chats && version < 10 {
            // Contacts past the event queue's first 256 were lost: ask for them again.
            db.execute_batch("DELETE FROM meta WHERE key = 'synced'")?;
        }
        if has_chats && version < 11 {
            let has: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('chats') WHERE name = 'stranger'",
                [],
                |row| row.get(0),
            )?;
            if !has {
                db.execute_batch(
                    "ALTER TABLE chats ADD COLUMN stranger INTEGER NOT NULL DEFAULT 0",
                )?;
            }
        }
        if has_chats && version < 12 {
            let has: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('chats') WHERE name = 'kind'",
                [],
                |row| row.get(0),
            )?;
            if !has {
                db.execute_batch(
                    "ALTER TABLE chats ADD COLUMN kind TEXT NOT NULL DEFAULT '';
                     ALTER TABLE chats ADD COLUMN readonly INTEGER NOT NULL DEFAULT 0",
                )?;
            }
        }
        if has_chats && version < 13 {
            let has: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('chats') WHERE name = 'labels'",
                [],
                |row| row.get(0),
            )?;
            if !has {
                db.execute_batch(
                    "ALTER TABLE chats ADD COLUMN labels TEXT NOT NULL DEFAULT '';
                     ALTER TABLE chats ADD COLUMN draft TEXT NOT NULL DEFAULT ''",
                )?;
            }
        }
        if has_chats && version < 14 {
            for (table, column, sql) in [
                (
                    "chats",
                    "person",
                    "ALTER TABLE chats ADD COLUMN person TEXT NOT NULL DEFAULT ''",
                ),
                (
                    "chats",
                    "org",
                    "ALTER TABLE chats ADD COLUMN org TEXT NOT NULL DEFAULT ''",
                ),
                (
                    "chats",
                    "members",
                    "ALTER TABLE chats ADD COLUMN members INTEGER NOT NULL DEFAULT 0",
                ),
                (
                    "chats",
                    "loud",
                    "ALTER TABLE chats ADD COLUMN loud INTEGER NOT NULL DEFAULT 0",
                ),
                (
                    "messages",
                    "parent",
                    "ALTER TABLE messages ADD COLUMN parent TEXT NOT NULL DEFAULT ''",
                ),
                (
                    "messages",
                    "in_chat",
                    "ALTER TABLE messages ADD COLUMN in_chat INTEGER NOT NULL DEFAULT 0",
                ),
            ] {
                let has: bool = db.query_row(
                    "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
                    params![table, column],
                    |row| row.get(0),
                )?;
                if !has {
                    db.execute_batch(sql)?;
                }
            }
        }
        if has_chats && version < 15 {
            let has: bool = db.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('messages') WHERE name = 'quoted_id'",
                [],
                |row| row.get(0),
            )?;
            if !has {
                db.execute_batch(
                    "ALTER TABLE messages ADD COLUMN quoted_id TEXT NOT NULL DEFAULT ''",
                )?;
            }
        }
        db.execute_batch(
            "CREATE INDEX IF NOT EXISTS messages_by_parent ON messages (chat, parent, ts)",
        )?;
        if version != VERSION {
            db.pragma_update(None, "user_version", VERSION)?;
        }
        Ok(Self {
            db: Mutex::new(db),
            quiet_groups: AtomicBool::new(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::status;

    #[test]
    fn the_first_store_is_carried_over() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE chats (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', push_name TEXT NOT NULL DEFAULT '',
                is_group INTEGER NOT NULL DEFAULT 0, unread INTEGER NOT NULL DEFAULT 0, last_ts INTEGER NOT NULL DEFAULT 0,
                last_text TEXT NOT NULL DEFAULT '', muted_until INTEGER NOT NULL DEFAULT 0, archived INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE messages (chat TEXT NOT NULL, id TEXT NOT NULL, sender TEXT NOT NULL, sender_name TEXT NOT NULL,
                from_me INTEGER NOT NULL, ts INTEGER NOT NULL, kind TEXT NOT NULL, text TEXT NOT NULL,
                PRIMARY KEY (chat, id)) WITHOUT ROWID;
             INSERT INTO chats (id, push_name, unread, last_ts, last_text) VALUES ('1@lid', 'Judy', 1, 5, 'you up?');
             INSERT INTO chats (id, name, is_group, last_ts) VALUES ('9@g.us', 'Family', 1, 4);
             INSERT INTO messages VALUES ('1@lid', 'm', '1@lid', 'Judy', 0, 5, 'text', 'you up?');",
        )
        .unwrap();
        let store = Store::prepare(db).unwrap();
        let chats = store.chats(10, "").unwrap();
        assert_eq!(
            chats.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["~\u{202f}Judy", "Family"]
        );
        let shown = store.messages("1@lid", 0, 10).unwrap();
        assert_eq!(
            (shown[0].name.as_str(), shown[0].status),
            ("~\u{202f}Judy", status::SENT)
        );
    }
}
