//! Slack's own search (`search.messages`, the 20 newest matches), brought into the store
//! before the store is searched, so what was said long ago is found too. The account view's
//! find lists the chats those matches are in.

use std::sync::Arc;

use anyhow::Result;
use log::warn;
use serde_json::{Value, json};

use super::{Sl, people, sync};
use crate::store::Chat;

const MATCHES: &str = "20";

/// A match as a message of its chat: (chat, the message as history gives it).
pub fn message_of(found: &Value) -> Option<(String, Value)> {
    let chat = found
        .pointer("/channel/id")
        .and_then(Value::as_str)?
        .to_string();
    let mut message = found.clone();
    let object = message.as_object_mut()?;
    for key in [
        "channel",
        "iid",
        "score",
        "db_message",
        "permalink",
        "team",
        "no_reactions",
    ] {
        object.remove(key);
    }
    if object.get("bot_id").is_none() {
        object.remove("username");
    }
    object.insert("type".into(), json!("message"));
    let permalink = found
        .get("permalink")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if object.get("thread_ts").is_none()
        && let Some(thread) = permalink
            .split(['?', '&'])
            .find_map(|part| part.strip_prefix("thread_ts="))
    {
        object.insert("thread_ts".into(), json!(thread));
    }
    Some((chat, message))
}

/// Asks Slack's search (in `chat`, or everywhere); what it finds in chats here is kept.
/// The chats it was found in, the newest match first.
pub async fn search(sl: &Arc<Sl>, chat: &str, query: &str) -> Result<Vec<String>> {
    let query = query.trim();
    if query.is_empty() || chat.starts_with('~') {
        return Ok(Vec::new());
    }
    let asked = if chat.is_empty() {
        query.to_string()
    } else {
        format!("{query} in:<#{chat}>")
    };
    let answer = sl
        .api()?
        .call(
            "search.messages",
            &[
                ("query", &asked),
                ("count", MATCHES),
                ("sort", "timestamp"),
                ("sort_dir", "desc"),
                ("highlight", "false"),
            ],
        )
        .await?;
    let mut chats = Vec::new();
    let mut wanted = Vec::new();
    for found in answer
        .pointer("/messages/matches")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some((chat, message)) = message_of(found) else {
            continue;
        };
        if sl.store.kind(&chat).is_empty() {
            continue;
        }
        let held = message
            .get("ts")
            .and_then(Value::as_str)
            .is_some_and(|ts| sl.store.message(&chat, ts).ok().flatten().is_some());
        if held {
            if !chats.contains(&chat) {
                chats.push(chat);
            }
            continue;
        }
        match sync::keep(sl, &chat, &message, false) {
            Ok(Some((incoming, _))) => wanted.push(incoming.sender),
            Ok(None) => continue,
            Err(e) => {
                warn!("keeping what search found in {chat}: {e:#}");
                continue;
            }
        }
        super::emoji_wanted(sl, &message);
        if !chats.contains(&chat) {
            chats.push(chat);
        }
    }
    let sl = sl.clone();
    tokio::spawn(async move {
        people::want(
            &sl,
            wanted
                .into_iter()
                .filter(|id| id.starts_with(['U', 'W']))
                .collect(),
        )
        .await
    });
    Ok(chats)
}

/// The account view's find: the chats Slack's search finds `query` in, the newest match
/// first, then the chats whose name holds it.
pub async fn find_chats(sl: &Arc<Sl>, query: &str, limit: u32) -> Result<Vec<Chat>> {
    let mut found: Vec<Chat> = Vec::new();
    for id in search(sl, "", query).await? {
        if let Some(chat) = sl.store.chat(&id)? {
            found.push(chat);
        }
    }
    for chat in sl.store.chats(limit, query)? {
        if chat.ts > 0 && !chat.id.starts_with('~') && !found.iter().any(|f| f.id == chat.id) {
            found.push(chat);
        }
    }
    found.truncate(limit as usize);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_is_its_chats_message() {
        let found = json!({"iid": "x", "team": "T1", "score": 0, "type": "im", "user": "U1", "username": "alice.smith",
            "ts": "1795038851.056079", "text": "standup at 10", "no_reactions": true,
            "channel": {"id": "D1", "is_im": true, "name": "U1"},
            "permalink": "https://x.slack.com/archives/C1/p1795038851056079?thread_ts=1795038800.000100&cid=C1"});
        let (chat, message) = message_of(&found).unwrap();
        assert_eq!(chat, "D1");
        assert_eq!(
            message,
            json!({"type": "message", "user": "U1", "ts": "1795038851.056079", "text": "standup at 10", "thread_ts": "1795038800.000100"})
        );
        let bot = json!({"type": "message", "bot_id": "B1", "username": "Deploys", "ts": "1.0", "text": "", "channel": {"id": "C1"}});
        assert_eq!(message_of(&bot).unwrap().1["username"], "Deploys");
        assert!(message_of(&json!({"ts": "1.0"})).is_none());
    }
}
