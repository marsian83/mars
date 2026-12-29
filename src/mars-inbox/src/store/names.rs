use crate::lock::lock;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use super::{Chat, Shown, Store};

macro_rules! also_of {
    ($who:literal) => {
        concat!("k.alias_of = ", $who, " AND k.alias_of != ''")
    };
}

macro_rules! known {
    ($who:literal) => {
        concat!(
            "COALESCE((SELECT k.name FROM people k WHERE (k.id = ",
            $who,
            " OR ",
            also_of!($who),
            ") AND k.name != ''
                ORDER BY k.id = ",
            $who,
            " DESC LIMIT 1), ''),
             COALESCE((SELECT k.push_name FROM people k WHERE (k.id = ",
            $who,
            " OR ",
            also_of!($who),
            ") AND k.push_name != ''
                ORDER BY k.id = ",
            $who,
            " DESC LIMIT 1), ''),
             CASE WHEN ",
            $who,
            " LIKE '%@s.whatsapp.net' THEN ",
            $who,
            " ELSE COALESCE((SELECT k.id FROM people k
                WHERE ",
            also_of!($who),
            " AND k.id LIKE '%@s.whatsapp.net' LIMIT 1), '') END"
        )
    };
}

pub(super) struct Named {
    name: String,
    id: String,
    mine: bool,
}

#[derive(Default)]
pub(super) struct Names {
    pub(super) saved: String,
    pub(super) own: String,
    pub(super) number: String,
}

pub(super) fn person_title_and_about(names: &Names, id: &str, me: &str) -> (String, String) {
    let is_me = !me.is_empty() && (names.number == me || id == me);
    let name = title(names, id, false, is_me);
    let own = names.own.trim();
    let about = if names.saved.is_empty() && !is_me && !own.is_empty() && !name.contains(own) {
        format!("~\u{202f}{own}")
    } else {
        String::new()
    };
    (name, about)
}

pub(super) fn title(names: &Names, id: &str, member: bool, me: bool) -> String {
    let Names { saved, own, number } = names;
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

pub(crate) fn phone(id: &str) -> String {
    let digits = id.split(['@', ':', '.']).next().unwrap_or(id);
    match digits.strip_prefix("91") {
        Some(rest) if rest.len() == 10 && rest.bytes().all(|b| b.is_ascii_digit()) => {
            format!("+91 {} {}", &rest[..5], &rest[5..])
        }
        _ => format!("+{digits}"),
    }
}

pub(crate) fn fallback_name(id: &str) -> String {
    match id.split_once('@') {
        Some((user, "s.whatsapp.net")) => phone(user),
        Some((user, _)) => user.to_string(),
        None => id.to_string(),
    }
}

impl Store {
    pub(crate) fn contacts(&self) -> Result<Vec<String>> {
        let db = lock(&self.db);
        let mut query = db.prepare(
            "SELECT id FROM people WHERE name != '' AND alias_of = '' AND id NOT LIKE '%@g.us' AND id NOT LIKE '%@broadcast'",
        )?;
        let rows = query.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn other_id(&self, id: &str) -> Option<String> {
        let db = lock(&self.db);
        db.query_row(
            "SELECT id FROM people WHERE alias_of = ?1 AND alias_of != '' UNION SELECT alias_of FROM people WHERE id = ?1 AND alias_of != '' LIMIT 1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub(crate) fn set_person(
        &self,
        id: &str,
        name: Option<&str>,
        push_name: Option<&str>,
    ) -> Result<()> {
        let db = lock(&self.db);
        db.execute(
            "INSERT INTO people (id, name, push_name) VALUES (?1, COALESCE(?2, ''), COALESCE(?3, ''))
             ON CONFLICT (id) DO UPDATE SET
                name = COALESCE(NULLIF(?2, ''), name),
                push_name = COALESCE(NULLIF(?3, ''), push_name)",
            params![id, name, push_name],
        )?;
        Ok(())
    }

    pub(crate) fn set_alias(&self, other: &str, id: &str) -> Result<()> {
        if other == id {
            return Ok(());
        }
        let db = lock(&self.db);
        db.execute(
            "INSERT INTO people (id, alias_of) VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET alias_of = excluded.alias_of",
            params![other, id],
        )?;
        Ok(())
    }

    pub(crate) fn name_of(&self, id: &str, pushed: &str, member: bool) -> String {
        let db = lock(&self.db);
        let me = Self::me(&db);
        let mut names = Self::known_names(&db, id);
        if names.own.is_empty() {
            names.own = pushed.to_string();
        }
        let is_me = !me.is_empty() && (names.number == me || id == me);
        title(&names, id, member, is_me)
    }

    pub(crate) fn person_chat(&self, id: &str) -> Option<Chat> {
        if id.ends_with("@g.us") {
            return None;
        }
        let db = lock(&self.db);
        let names = Self::known_names(&db, id);
        if names.saved.is_empty() && names.own.is_empty() && names.number.is_empty() {
            return None;
        }
        let (name, about) = person_title_and_about(&names, id, &Self::me(&db));
        Some(Chat {
            id: id.to_string(),
            name,
            about,
            ..Chat::default()
        })
    }

    pub(crate) fn known_name(&self, id: &str) -> Option<String> {
        let name = self.name_of(id, "", true);
        let bare = id.split('@').next().unwrap_or(id);
        (name != bare).then_some(name)
    }

    pub(crate) fn number_of(&self, id: &str) -> Option<String> {
        if id.ends_with("@s.whatsapp.net") {
            return Some(id.to_string());
        }
        let db = lock(&self.db);
        let sql = format!("SELECT {}", known!("?1"));
        db.query_row(&sql, params![id], |row| row.get::<_, String>(2))
            .ok()
            .filter(|number| !number.is_empty())
    }

    pub(crate) fn has_number(&self, id: &str) -> bool {
        let db = lock(&self.db);
        let sql = format!("SELECT {}", known!("?1"));
        db.query_row(&sql, params![id], |row| row.get::<_, String>(2))
            .is_ok_and(|number| !number.is_empty())
    }

    pub(crate) fn named(&self, text: &str, group: bool) -> String {
        let db = lock(&self.db);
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
            out.push('@');
            let mention = before_ok
                .then(|| Self::mention_after(db, after, me, group))
                .flatten();
            let Some((one, used)) = mention else {
                rest = after;
                continue;
            };
            out.push_str(&one.name);
            named.push(one);
            rest = &after[used..];
        }
        out.push_str(rest);
        (out, named)
    }

    fn mention_after(
        db: &Connection,
        after: &str,
        me: &str,
        group: bool,
    ) -> Option<(Named, usize)> {
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if (5..=20).contains(&digits) && ends_a_word(after, digits) {
            return Some((Self::mentioned(db, &after[..digits], me), digits));
        }
        (group && after.starts_with("all") && ends_a_word(after, 3)).then(|| {
            let everyone = Named {
                name: "all".to_string(),
                id: String::new(),
                mine: true,
            };
            (everyone, 3)
        })
    }

    fn known_names(db: &Connection, id: &str) -> Names {
        let sql = format!("SELECT {}", known!("?1"));
        db.prepare_cached(&sql)
            .and_then(|mut query| {
                query.query_row(params![id], |row| {
                    Ok(Names {
                        saved: row.get(0)?,
                        own: row.get(1)?,
                        number: row.get(2)?,
                    })
                })
            })
            .unwrap_or_default()
    }

    fn mentioned(db: &Connection, user: &str, me: &str) -> Named {
        let own_lid = Self::meta_in(db, "lid");
        let mut fallback = None;
        for id in [format!("{user}@lid"), format!("{user}@s.whatsapp.net")] {
            let names = Self::known_names(db, &id);
            if (!me.is_empty() && (names.number == me || id == me))
                || own_lid.as_deref() == Some(user)
            {
                return Named {
                    name: "You".to_string(),
                    id,
                    mine: true,
                };
            }
            if !names.saved.is_empty() || !names.own.is_empty() {
                return Named {
                    name: title(&names, &id, true, false),
                    id,
                    mine: false,
                };
            }
            let plausible = id.ends_with("@lid") || user.len() <= 13;
            if fallback.is_none() && !names.number.is_empty() && plausible {
                fallback = Some(Named {
                    name: phone(&names.number),
                    id,
                    mine: false,
                });
            }
        }
        if let Some(found) = fallback {
            return found;
        }
        Self::group_mentioned(db, user)
    }

    fn group_mentioned(db: &Connection, user: &str) -> Named {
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

    pub(super) fn name_repliers(db: &Connection, shown: &mut Shown) {
        for (who, _) in &mut shown.repliers {
            let names = Self::known_names(db, who);
            *who = title(&names, who, true, false);
        }
    }
}

fn ends_a_word(after: &str, len: usize) -> bool {
    after[len..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_alphanumeric())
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

    #[test]
    fn a_bare_id_is_not_a_known_name() {
        let store = Store::in_memory().unwrap();
        assert_eq!(store.known_name("12345"), None);
        assert_eq!(store.known_name("12345@lid"), None);
        assert_eq!(
            store.known_name("155501@s.whatsapp.net").as_deref(),
            Some("+155501")
        );
    }
}
