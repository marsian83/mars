use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use super::{Shown, Store};

/// A person's names and number, wherever of their two ids they were kept: (saved, their
/// own, the id with their number), as SQL over the id in `who`.
macro_rules! known {
    ($who:literal) => {
        concat!(
            "COALESCE((SELECT k.name FROM people k WHERE (k.id = ",
            $who,
            " OR k.alias_of = ",
            $who,
            ") AND k.name != ''
                ORDER BY k.id = ",
            $who,
            " DESC LIMIT 1), ''),
             COALESCE((SELECT k.push_name FROM people k WHERE (k.id = ",
            $who,
            " OR k.alias_of = ",
            $who,
            ") AND k.push_name != ''
                ORDER BY k.id = ",
            $who,
            " DESC LIMIT 1), ''),
             CASE WHEN ",
            $who,
            " LIKE '%@s.whatsapp.net' THEN ",
            $who,
            " ELSE COALESCE((SELECT k.id FROM people k
                WHERE k.alias_of = ",
            $who,
            " AND k.id LIKE '%@s.whatsapp.net' LIMIT 1), '') END"
        )
    };
}

/// One a text mentions (see `Store::with_names`).
pub(super) struct Named {
    name: String,
    id: String,
    mine: bool,
}

/// What to call someone, as WhatsApp does. As a chat's title: the name you saved for them,
/// else their number, else the name they gave themselves, marked as theirs ("~ Alice").
/// As a group's member (`member`), their own name comes before their number. Yourself:
/// your name and "(You)".
pub(super) fn title(
    saved: &str,
    own: &str,
    number: &str,
    id: &str,
    member: bool,
    me: bool,
) -> String {
    let theirs = (!own.trim().is_empty()).then(|| format!("~\u{202f}{}", own.trim()));
    let number = (!number.is_empty()).then(|| phone(number));
    let saved = (!saved.trim().is_empty()).then(|| saved.trim().to_string());
    if me {
        let name = saved.or_else(|| (!own.trim().is_empty()).then(|| own.trim().to_string()));
        return name.map_or_else(|| "You".to_string(), |name| format!("{name} (You)"));
    }
    let found = if member {
        saved.or(theirs).or(number)
    } else {
        saved.or(number).or(theirs)
    };
    found.unwrap_or_else(|| fallback_name(id))
}

/// A number as it is read out: "+91 98765 43210". Only India's is spaced (the rest of the
/// world's lengths vary by country); any other stays "+" and its digits.
pub fn phone(id: &str) -> String {
    let digits = id.split(['@', ':', '.']).next().unwrap_or(id);
    match digits.strip_prefix("91") {
        Some(rest) if rest.len() == 10 && rest.bytes().all(|b| b.is_ascii_digit()) => {
            format!("+91 {} {}", &rest[..5], &rest[5..])
        }
        _ => format!("+{digits}"),
    }
}

pub fn fallback_name(id: &str) -> String {
    match id.split_once('@') {
        Some((user, "s.whatsapp.net")) => phone(user),
        Some((user, _)) => user.to_string(),
        None => id.to_string(),
    }
}

impl Store {
    /// The people in the address book (each once: under the id they're kept by).
    pub fn contacts(&self) -> Result<Vec<String>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare(
            "SELECT id FROM people WHERE name != '' AND alias_of = '' AND id NOT LIKE '%@g.us' AND id NOT LIKE '%@broadcast'",
        )?;
        let rows = query.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The other id a person is known by (their number's where this is their hidden one, and
    /// the other way), if we know it.
    pub fn other_id(&self, id: &str) -> Option<String> {
        let db = self.db.lock().unwrap();
        db.query_row(
            "SELECT id FROM people WHERE alias_of = ?1 UNION SELECT alias_of FROM people WHERE id = ?1 AND alias_of != '' LIMIT 1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    /// A person's names. `None` (or empty) leaves one as it is.
    pub fn set_person(&self, id: &str, name: Option<&str>, push_name: Option<&str>) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO people (id, name, push_name) VALUES (?1, COALESCE(?2, ''), COALESCE(?3, ''))
             ON CONFLICT (id) DO UPDATE SET
                name = COALESCE(NULLIF(?2, ''), name),
                push_name = COALESCE(NULLIF(?3, ''), push_name)",
            params![id, name, push_name],
        )?;
        Ok(())
    }

    /// `other` is another id of the person kept under `id` (their phone number's, beside the hidden one).
    pub fn set_alias(&self, other: &str, id: &str) -> Result<()> {
        if other == id {
            return Ok(());
        }
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO people (id, alias_of) VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET alias_of = excluded.alias_of",
            params![other, id],
        )?;
        Ok(())
    }

    /// A person as we would call them, if we know.
    /// What to call someone (see `title`): as a chat's title, or (`member`) as one of a
    /// group's. `pushed`: the name they just gave, where none of theirs is kept yet.
    pub fn name_of(&self, id: &str, pushed: &str, member: bool) -> String {
        let db = self.db.lock().unwrap();
        let me = Self::me(&db);
        let sql = format!("SELECT {}", known!("?1"));
        let found: Option<(String, String, String)> = db
            .query_row(&sql, params![id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()
            .ok()
            .flatten();
        let (saved, own, number) = found.unwrap_or_default();
        let own = if own.is_empty() {
            pushed.to_string()
        } else {
            own
        };
        let is_me = !me.is_empty() && (number == me || id == me);
        title(&saved, &own, &number, id, member, is_me)
    }

    /// Their phone number's id (digits@s.whatsapp.net), if we know it.
    pub fn number_of(&self, id: &str) -> Option<String> {
        if id.ends_with("@s.whatsapp.net") {
            return Some(id.to_string());
        }
        let db = self.db.lock().unwrap();
        let sql = format!("SELECT {}", known!("?1"));
        db.query_row(&sql, params![id], |row| row.get::<_, String>(2))
            .ok()
            .filter(|number| !number.is_empty())
    }

    /// Whether we know their number.
    pub fn has_number(&self, id: &str) -> bool {
        let db = self.db.lock().unwrap();
        let sql = format!("SELECT {}", known!("?1"));
        db.query_row(&sql, params![id], |row| row.get::<_, String>(2))
            .is_ok_and(|number| !number.is_empty())
    }

    /// `text` with the people it mentions by name (see `with_names`).
    pub fn named(&self, text: &str, group: bool) -> String {
        let db = self.db.lock().unwrap();
        Self::with_names(&db, text, &Self::me(&db), group).0
    }

    pub(super) fn name_mentions(db: &Connection, shown: &mut Shown, me: &str, group: bool) {
        let (text, named) = Self::with_names(db, &shown.text, me, group);
        shown.text = text;
        shown.for_you = !shown.me && named.iter().any(|one| one.mine);
        (shown.mentions, shown.mention_ids) =
            named.into_iter().map(|one| (one.name, one.id)).unzip();
        shown.quoted = Self::with_names(db, &shown.quoted, me, group).0;
    }

    /// A text with each one it mentions named. WhatsApp writes a mention as "@" and the
    /// first part of an id (a person's number, their hidden id's digits, a group's), and
    /// says whom it means beside the text, which we needn't keep: the digits find them.
    /// "@all" in a group is everyone. Gives the text as it reads, and whom it names.
    pub(super) fn with_names(
        db: &Connection,
        text: &str,
        me: &str,
        group: bool,
    ) -> (String, Vec<Named>) {
        if !text.contains('@') {
            return (text.to_string(), Vec::new());
        }
        let mut out = String::with_capacity(text.len());
        let mut named = Vec::new();
        let mut rest = text;
        while let Some(at) = rest.find('@') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            let before_ok = out
                .chars()
                .last()
                .is_none_or(|c| !c.is_alphanumeric() && c != '@');
            let ends_ok = |len: usize| {
                after[len..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric())
            };
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            out.push('@');
            if before_ok && (5..=20).contains(&digits) && ends_ok(digits) {
                let one = Self::mentioned(db, &after[..digits], me);
                out.push_str(&one.name);
                named.push(one);
                rest = &after[digits..];
            } else if before_ok && group && after.starts_with("all") && ends_ok(3) {
                out.push_str("all");
                named.push(Named {
                    name: "all".to_string(),
                    id: String::new(),
                    mine: true,
                });
                rest = &after[3..];
            } else {
                rest = after;
            }
        }
        out.push_str(rest);
        (out, named)
    }

    /// Whom the digits of a mention mean: a person by whichever of their ids we know them
    /// by, named as a group's member is (yourself: "You"); else a group of yours.
    fn mentioned(db: &Connection, user: &str, me: &str) -> Named {
        let sql = format!("SELECT {}", known!("?1"));
        let own_lid = Self::meta_in(db, "lid");
        let mut fallback = None;
        for id in [format!("{user}@lid"), format!("{user}@s.whatsapp.net")] {
            let found: (String, String, String) = db
                .prepare_cached(&sql)
                .and_then(|mut query| {
                    query.query_row(params![id], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })
                })
                .unwrap_or_default();
            let (saved, own, number) = found;
            if (!me.is_empty() && (number == me || id == me)) || own_lid.as_deref() == Some(user) {
                return Named {
                    name: "You".to_string(),
                    id,
                    mine: true,
                };
            }
            if !saved.is_empty() || !own.is_empty() {
                return Named {
                    name: title(&saved, &own, &number, &id, true, false),
                    id,
                    mine: false,
                };
            }
            // a number we know is theirs; digits that could be a phone number at all
            let plausible = id.ends_with("@lid") || user.len() <= 13;
            if fallback.is_none() && !number.is_empty() && plausible {
                fallback = Some(Named {
                    name: phone(&number),
                    id,
                    mine: false,
                });
            }
        }
        if let Some(found) = fallback {
            return found;
        }
        // a group (a community's, mentioned in another of its groups)
        let group = format!("{user}@g.us");
        let subject: Option<String> = db
            .query_row(
                "SELECT NULLIF(name, '') FROM chats WHERE id = ?1",
                params![group],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten();
        match subject {
            Some(subject) => Named {
                name: subject,
                id: group,
                mine: false,
            },
            None => Named {
                name: user.to_string(),
                id: String::new(),
                mine: false,
            },
        }
    }

    /// The repliers of a message as names (they come from `shown` as ids).
    pub(super) fn name_repliers(db: &Connection, shown: &mut Shown) {
        if shown.repliers.is_empty() {
            return;
        }
        let sql = format!("SELECT {}", known!("?1"));
        for (who, _) in &mut shown.repliers {
            let found: (String, String, String) = db
                .prepare_cached(&sql)
                .and_then(|mut query| {
                    query.query_row(params![&*who], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })
                })
                .unwrap_or_default();
            *who = title(&found.0, &found.1, &found.2, who, true, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_names() {
        assert_eq!(fallback_name("155501@s.whatsapp.net"), "+155501");
        assert_eq!(phone("919876543210@s.whatsapp.net"), "+91 98765 43210");
        assert_eq!(phone("4915112345678"), "+4915112345678");
    }
}
