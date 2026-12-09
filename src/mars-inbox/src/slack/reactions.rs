use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::{Sl, emoji};

pub(super) fn shown_as(name: &str) -> String {
    emoji::character(name).map_or_else(|| format!(":{name}:"), str::to_string)
}

pub(super) fn name_for(emoji: &str) -> Option<String> {
    let emoji = emoji.trim();
    if let Some(name) = emoji
        .strip_prefix(':')
        .and_then(|e| e.strip_suffix(':'))
        .filter(|n| !n.is_empty())
    {
        return Some(name.to_string());
    }
    emoji::name_of(emoji).map(str::to_string)
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Seen {
    pub line: String,
    pub yours: Vec<String>,
    pub custom: Vec<String>,
}

pub(super) fn seen(raw: &Value, me: &str, is_custom: impl Fn(&str) -> bool) -> Seen {
    let mut counted: Vec<(String, u64, bool, String)> = raw
        .get("reactions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let name = r.get("name").and_then(Value::as_str)?;
            let users = r.get("users").and_then(Value::as_array);
            let count = r
                .get("count")
                .and_then(Value::as_u64)
                .or_else(|| users.map(|u| u.len() as u64))
                .unwrap_or(0);
            let mine = users.is_some_and(|u| u.iter().any(|id| id.as_str() == Some(me)));
            let shown = if is_custom(name) {
                format!(":{name}:")
            } else {
                shown_as(name)
            };
            (count > 0).then(|| (shown, count, mine, name.to_string()))
        })
        .collect();
    let yours = counted
        .iter()
        .filter(|r| r.2)
        .map(|r| r.0.clone())
        .collect();
    let custom = counted
        .iter()
        .filter(|r| is_custom(&r.3))
        .map(|r| r.3.clone())
        .collect();
    counted.sort_by_key(|r| std::cmp::Reverse(r.1));
    let line = counted
        .iter()
        .map(|(shown, count, _, _)| {
            if *count > 1 {
                format!("{shown} {count}")
            } else {
                shown.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    Seen {
        line,
        yours,
        custom,
    }
}

pub(super) fn apply(raw: &mut Value, name: &str, user: &str, added: bool) -> bool {
    if !raw.get("reactions").is_some_and(Value::is_array) {
        if !added {
            return false;
        }
        raw["reactions"] = json!([]);
    }
    let Some(reactions) = raw.get_mut("reactions").and_then(Value::as_array_mut) else {
        return false;
    };
    let at = reactions
        .iter()
        .position(|r| r.get("name").and_then(Value::as_str) == Some(name));
    match (at, added) {
        (None, false) => false,
        (None, true) => {
            reactions.push(json!({"name": name, "users": [user], "count": 1}));
            true
        }
        (Some(at), _) => {
            let reaction = &mut reactions[at];
            let users = reaction
                .get("users")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let has = users.iter().any(|u| u.as_str() == Some(user));
            if has == added {
                return false;
            }
            let count = reaction
                .get("count")
                .and_then(Value::as_u64)
                .unwrap_or(users.len() as u64);
            let users: Vec<Value> = if added {
                users
                    .into_iter()
                    .chain([Value::String(user.to_string())])
                    .collect()
            } else {
                users
                    .into_iter()
                    .filter(|u| u.as_str() != Some(user))
                    .collect()
            };
            let count = if added {
                count + 1
            } else {
                count.saturating_sub(1)
            };
            if count == 0 {
                reactions.remove(at);
            } else {
                reaction["users"] = Value::Array(users);
                reaction["count"] = json!(count);
            }
            true
        }
    }
}

pub(super) struct ReactionChange<'a> {
    pub(super) name: &'a str,
    pub(super) user: &'a str,
    pub(super) added: bool,
}

pub(super) async fn changed(
    sl: &Sl,
    chat: &str,
    message: &str,
    change: &ReactionChange<'_>,
) -> bool {
    let ReactionChange { name, user, added } = *change;
    let Ok(Some((Some(raw), _))) = sl.store.raw(chat, message) else {
        return false;
    };
    let Ok(mut raw) = serde_json::from_slice::<Value>(&raw) else {
        return false;
    };
    if !apply(&mut raw, name, user, added) {
        return false;
    }
    if sl
        .store
        .set_raw(chat, message, &serde_json::to_vec(&raw).unwrap_or_default())
        .is_err()
    {
        return false;
    }
    sl.announce(chat, message).await;
    true
}

fn my_reactions(raw: Option<&Value>, me: &str) -> Vec<String> {
    raw.and_then(|raw| raw.get("reactions"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|r| {
            r.get("users")
                .and_then(Value::as_array)
                .is_some_and(|u| u.iter().any(|id| id.as_str() == Some(me)))
        })
        .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_string))
        .collect()
}

pub(super) async fn react(sl: &Arc<Sl>, chat: &str, message: &str, emoji: &str) -> Result<()> {
    let me = sl.me_id();
    let raw = sl
        .store
        .raw(chat, message)?
        .and_then(|(raw, _)| raw)
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
    let mine = my_reactions(raw.as_ref(), &me);
    let changes: Vec<(String, bool)> = if emoji.trim().is_empty() {
        mine.into_iter().map(|name| (name, false)).collect()
    } else {
        let Some(name) = name_for(emoji) else {
            bail!("Slack has no name for {emoji}")
        };
        let on = !mine.contains(&name);
        vec![(name, on)]
    };
    let api = sl.api()?;
    for (name, on) in changes {
        let method = if on {
            "reactions.add"
        } else {
            "reactions.remove"
        };
        match api
            .call(
                method,
                &[("channel", chat), ("timestamp", message), ("name", &name)],
            )
            .await
        {
            Ok(_) => {}
            Err(e)
                if super::api::is_code(&e, "already_reacted")
                    || super::api::is_code(&e, "no_reaction") => {}
            Err(e) => return Err(e),
        }
        changed(
            sl,
            chat,
            message,
            &ReactionChange {
                name: &name,
                user: &me,
                added: on,
            },
        )
        .await;
    }
    Ok(())
}

pub(super) fn reactors(sl: &Sl, chat: &str, message: &str) -> Vec<(String, Vec<String>)> {
    let me = sl.me_id();
    let Ok(Some((Some(raw), _))) = sl.store.raw(chat, message) else {
        return Vec::new();
    };
    let Ok(raw) = serde_json::from_slice::<Value>(&raw) else {
        return Vec::new();
    };
    raw.get("reactions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let name = r.get("name").and_then(Value::as_str)?;
            let shown = if sl.is_custom(name) {
                format!(":{name}:")
            } else {
                shown_as(name)
            };
            let names = r
                .get("users")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|id| {
                    if id == me {
                        "You".to_string()
                    } else {
                        sl.person_name(id)
                    }
                })
                .collect();
            Some((shown, names))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactions_as_they_read() {
        let raw = json!({"reactions": [
            {"name": "heart", "users": ["U2"], "count": 1},
            {"name": "+1", "users": ["U1", "U_ME", "U3"], "count": 3},
            {"name": "partyparrot", "users": ["U_ME", "U2"], "count": 2},
            {"name": "gone", "users": [], "count": 0}
        ]});
        let seen = seen(&raw, "U_ME", |name| name == "partyparrot");
        assert_eq!(seen.line, "👍 3 :partyparrot: 2 ❤️");
        assert_eq!(seen.yours, ["👍", ":partyparrot:"]);
        assert_eq!(seen.custom, ["partyparrot"]);
        assert_eq!(super::seen(&json!({}), "U_ME", |_| false), Seen::default());
        assert_eq!(shown_as("+1::skin-tone-2"), "👍🏻");
        assert_eq!(shown_as("not_an_emoji"), ":not_an_emoji:");
        assert_eq!(name_for("👍").as_deref(), Some("+1"));
        assert_eq!(name_for(":partyparrot:").as_deref(), Some("partyparrot"));
        assert_eq!(name_for("::"), None);
    }

    #[test]
    fn reactions_come_and_go_in_the_kept_message() {
        let mut raw = json!({"ts": "1.0"});
        assert!(!apply(&mut raw, "heart", "U1", false));
        assert!(apply(&mut raw, "heart", "U1", true));
        assert!(!apply(&mut raw, "heart", "U1", true), "once each");
        assert!(apply(&mut raw, "heart", "U2", true));
        assert!(apply(&mut raw, "+1", "U2", true));
        assert_eq!(seen(&raw, "U2", |_| false).line, "❤️ 2 👍");
        assert!(apply(&mut raw, "heart", "U1", false));
        assert!(apply(&mut raw, "heart", "U2", false));
        assert_eq!(raw["reactions"].as_array().unwrap().len(), 1);
        assert_eq!(seen(&raw, "U2", |_| false).yours, ["👍"]);
    }
}
