use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use rusqlite::Connection;

use super::{Store, migrations};

const VERSION: i32 = 16;
const SCHEMA_VERSION: i32 = 15;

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

impl Store {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(db)
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Result<Self> {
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
        migrations::migrate(&db, if has_chats { version } else { SCHEMA_VERSION })?;
        db.execute_batch(
            "CREATE INDEX IF NOT EXISTS messages_by_parent ON messages (chat, parent, ts);
             CREATE INDEX IF NOT EXISTS chats_by_person ON chats (person) WHERE person != '';",
        )?;
        if let Err(e) = db.execute_batch(
            "CREATE INDEX IF NOT EXISTS people_by_alias ON people (alias_of) WHERE alias_of != ''",
        ) {
            log::warn!("people's other ids are not indexed until a later start: {e}");
        }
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
    use crate::lock::lock;
    use crate::store::status;

    #[test]
    fn a_store_from_before_whole_marks_gets_them_and_keeps_its_chats() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db.execute("INSERT INTO chats (id) VALUES ('c')", [])
            .unwrap();
        db.pragma_update(None, "user_version", SCHEMA_VERSION)
            .unwrap();
        let store = Store::prepare(db).unwrap();
        assert_eq!(store.whole("c"), None);
        store.set_whole("c", "9", 9).unwrap();
        assert_eq!(store.whole("c"), Some(("9".to_string(), 9)));
        assert!(store.chat("c").unwrap().is_some());
    }

    fn indexes_people_by_alias(store: &Store) -> bool {
        lock(&store.db)
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'people_by_alias'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn a_store_already_at_this_version_gets_the_alias_index() {
        let db = Connection::open_in_memory().unwrap();
        let store = Store::prepare(db).unwrap();
        let db = store.db.into_inner().unwrap();
        db.execute_batch("DROP INDEX people_by_alias").unwrap();
        assert!(indexes_people_by_alias(&Store::prepare(db).unwrap()));
    }

    #[test]
    fn a_store_with_no_room_for_the_alias_index_still_opens() {
        let store = Store::prepare(Connection::open_in_memory().unwrap()).unwrap();
        let db = store.db.into_inner().unwrap();
        db.execute_batch("DROP INDEX people_by_alias; VACUUM")
            .unwrap();
        let pages: i64 = db
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        db.pragma_update(None, "max_page_count", pages).unwrap();
        assert!(!indexes_people_by_alias(&Store::prepare(db).unwrap()));
    }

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
        assert!(indexes_people_by_alias(&store));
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
