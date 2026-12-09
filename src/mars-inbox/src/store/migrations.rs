use anyhow::Result;
use rusqlite::{Connection, params};

const FROM_1: &str = "
INSERT OR IGNORE INTO people (id, name, push_name) SELECT id, name, push_name FROM chats WHERE is_group = 0;
UPDATE chats SET name = '' WHERE is_group = 0;
ALTER TABLE chats DROP COLUMN push_name;
ALTER TABLE messages ADD COLUMN quoted TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN status INTEGER NOT NULL DEFAULT 1;
ALTER TABLE messages ADD COLUMN raw BLOB;
ALTER TABLE messages ADD COLUMN media TEXT NOT NULL DEFAULT '';
";

type Step = fn(&Connection) -> Result<()>;

const STEPS: [(i32, Step); 13] = [
    (2, to_2),
    (3, to_3),
    (4, to_4),
    (5, to_5),
    (6, to_6),
    (7, to_7),
    (8, to_8),
    (10, to_10),
    (11, to_11),
    (12, to_12),
    (13, to_13),
    (14, to_14),
    (15, to_15),
];

pub(super) fn migrate(db: &Connection, version: i32) -> Result<()> {
    for (target, step) in STEPS {
        if version < target {
            step(db)?;
        }
    }
    Ok(())
}

fn to_2(db: &Connection) -> Result<()> {
    Ok(db.execute_batch(FROM_1)?)
}

fn to_4(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "messages",
        "edited",
        "ALTER TABLE messages ADD COLUMN edited INTEGER NOT NULL DEFAULT 0",
    )
}

fn to_6(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "chats",
        "mentioned",
        "ALTER TABLE chats ADD COLUMN mentioned INTEGER NOT NULL DEFAULT 0",
    )
}

fn to_7(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "chats",
        "expiration",
        "ALTER TABLE chats ADD COLUMN expiration INTEGER NOT NULL DEFAULT 0",
    )
}

fn to_8(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "messages",
        "starred",
        "ALTER TABLE messages ADD COLUMN starred INTEGER NOT NULL DEFAULT 0",
    )
}

fn to_10(db: &Connection) -> Result<()> {
    Ok(db.execute_batch("DELETE FROM meta WHERE key = 'synced'")?)
}

fn to_11(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "chats",
        "stranger",
        "ALTER TABLE chats ADD COLUMN stranger INTEGER NOT NULL DEFAULT 0",
    )
}

fn to_12(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "chats",
        "kind",
        "ALTER TABLE chats ADD COLUMN kind TEXT NOT NULL DEFAULT '';
         ALTER TABLE chats ADD COLUMN readonly INTEGER NOT NULL DEFAULT 0",
    )
}

fn to_13(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "chats",
        "labels",
        "ALTER TABLE chats ADD COLUMN labels TEXT NOT NULL DEFAULT '';
         ALTER TABLE chats ADD COLUMN draft TEXT NOT NULL DEFAULT ''",
    )
}

fn to_15(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "messages",
        "quoted_id",
        "ALTER TABLE messages ADD COLUMN quoted_id TEXT NOT NULL DEFAULT ''",
    )
}

fn has_column(db: &Connection, table: &str, column: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
        params![table, column],
        |row| row.get(0),
    )?)
}

fn add_missing_column(db: &Connection, table: &str, column: &str, sql: &str) -> Result<()> {
    if !has_column(db, table, column)? {
        db.execute_batch(sql)?;
    }
    Ok(())
}

fn to_3(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "people",
        "alias_of",
        "ALTER TABLE people ADD COLUMN alias_of TEXT NOT NULL DEFAULT ''",
    )?;
    db.execute_batch(
        "DELETE FROM meta WHERE key = 'synced';
         DELETE FROM people WHERE id LIKE '%@newsletter';
         UPDATE messages SET sender = substr(sender, 1, instr(sender, ':') - 1) || substr(sender, instr(sender, '@'))
            WHERE instr(sender, ':') > 0 AND instr(sender, ':') < instr(sender, '@');",
    )?;
    Ok(())
}

fn to_5(db: &Connection) -> Result<()> {
    add_missing_column(
        db,
        "chats",
        "pinned",
        "ALTER TABLE chats ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
    )?;
    add_missing_column(
        db,
        "chats",
        "marked",
        "ALTER TABLE chats ADD COLUMN marked INTEGER NOT NULL DEFAULT 0",
    )?;
    db.execute_batch("DELETE FROM meta WHERE key = 'synced'")?;
    Ok(())
}

fn to_14(db: &Connection) -> Result<()> {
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
        add_missing_column(db, table, column, sql)?;
    }
    Ok(())
}
