use crate::clock::unix_now;
use std::io::Read as _;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use log::warn;
use serde_json::{Value, json};

use super::sync::{self, SCHEDULED};
use super::{Sl, rich, text};
use crate::clock::whole_secs;
use crate::store::{Message, Rewrite, status};

const AFTER_SENDING: Duration = Duration::from_secs(10);
const ABOUT_TO_GO: Duration = Duration::from_secs(5);
const PUT_BACK_FOR: Duration = Duration::from_mins(1);

fn new_id() -> String {
    let mut bytes = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_err()
    {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes = nanos.to_le_bytes();
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = crate::store::hex(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn padded(ts: &str) -> String {
    let (seconds, fraction) = ts.split_once('.').unwrap_or((ts, ""));
    format!("{seconds}.{fraction:0<7}")
}

pub(super) fn scheduled_of(draft: &Value) -> Option<(String, String, String, i64)> {
    let flag = |key: &str| draft.get(key).and_then(Value::as_bool).unwrap_or(false);
    let at = draft
        .get("date_scheduled")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if at <= 0 || flag("is_sent") || flag("is_deleted") {
        return None;
    }
    let id = draft.get("id").and_then(Value::as_str)?.to_string();
    let destination = draft
        .get("destinations")
        .and_then(Value::as_array)
        .and_then(|d| d.first())?;
    let field = |key: &str| {
        destination
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let chat = field("channel_id");
    (!chat.is_empty()).then(|| (id, chat, field("thread_ts"), at))
}

fn destinations(draft: &Value) -> Value {
    let kept: Vec<Value> = draft
        .get("destinations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|destination| {
            let only: serde_json::Map<String, Value> = destination
                .iter()
                .filter(|(key, _)| matches!(key.as_str(), "channel_id" | "thread_ts" | "broadcast"))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            Value::Object(only)
        })
        .collect();
    Value::Array(kept)
}

fn kept(draft: &Value, chat: &str, parent: &str) -> Value {
    let pick = |key: &str| draft.get(key).cloned().unwrap_or(Value::Null);
    json!({
        "blocks": pick("blocks"),
        "_origin": chat,
        "_parent": parent,
        "_draft": {
            "id": pick("id"),
            "blocks": pick("blocks"),
            "destinations": destinations(draft),
            "file_ids": draft.get("file_ids").cloned().unwrap_or(json!([])),
            "last_updated_ts": pick("last_updated_ts"),
            "date_scheduled": pick("date_scheduled"),
        },
    })
}

fn keep(sl: &Sl, draft: &Value) -> Result<bool> {
    let Some((id, chat, parent, at)) = scheduled_of(draft) else {
        return Ok(false);
    };
    let raw = kept(draft, &chat, &parent);
    let words = text::read_message(&raw, &sl.names()).text;
    let raw = serde_json::to_vec(&raw)?;
    let me = sl.me_id();
    let row = Message {
        chat: SCHEDULED,
        id: &id,
        sender: &me,
        sender_name: "",
        from_me: true,
        ts: at,
        kind: "text",
        text: &words,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    if !sl.store.add_message(row, true, false)? {
        sl.store.rewrite(
            SCHEDULED,
            &id,
            Rewrite {
                ts: at,
                text: &words,
                raw: &raw,
            },
        )?;
    }
    Ok(true)
}

fn retitle(sl: &Sl) -> Result<()> {
    let rows = sl.store.messages(SCHEDULED, 0, 200)?;
    match rows.iter().min_by_key(|row| row.ts) {
        Some(soonest) => {
            let line = if rows.len() == 1 {
                soonest.text.clone()
            } else {
                format!("{} scheduled · {}", rows.len(), soonest.text)
            };
            sl.store.set_last(SCHEDULED, soonest.ts, &line)
        }
        None => sl.store.set_last(SCHEDULED, 0, ""),
    }
}

pub(super) async fn refresh(sl: &Arc<Sl>) -> Result<()> {
    let answer = sl
        .api()?
        .call("drafts.list", &[("is_active", "true"), ("limit", "100")])
        .await?;
    let mut ids = Vec::new();
    for draft in answer
        .get("drafts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match keep(sl, draft) {
            Ok(true) => ids.extend(draft.get("id").and_then(Value::as_str).map(str::to_string)),
            Ok(false) => {}
            Err(e) => warn!("a scheduled message: {e:#}"),
        }
    }
    let gone = sl.store.keep_only(SCHEDULED, &ids)?;
    retitle(sl)?;
    if let Some(bus) = sl.bus.get() {
        for id in &gone {
            bus.deleted(SCHEDULED, id).await;
        }
        for id in &ids {
            sl.announce(SCHEDULED, id).await;
        }
        bus.chat_changed(SCHEDULED).await;
    }
    wake_after_soonest(sl);
    Ok(())
}

fn wake_after_soonest(sl: &Arc<Sl>) {
    let turn = sl.scheduled_wake.fetch_add(1, Ordering::Relaxed) + 1;
    let now = unix_now();
    let after_sending = whole_secs(AFTER_SENDING);
    let soonest = sl.store.messages(SCHEDULED, 0, 200).ok().and_then(|rows| {
        rows.iter()
            .map(|row| row.ts)
            .filter(|ts| ts + after_sending > now)
            .min()
    });
    let Some(soonest) = soonest else { return };
    let wait = u64::try_from((soonest + after_sending - now).max(1)).unwrap_or(1);
    let sl = Arc::clone(sl);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        if sl.scheduled_wake.load(Ordering::Relaxed) == turn
            && let Err(e) = refresh(&sl).await
        {
            warn!("scheduled messages: {e:#}");
        }
    });
}

fn draft_of(sl: &Sl, id: &str) -> Result<Value> {
    let (raw, _) = sl
        .store
        .raw(SCHEDULED, id)?
        .ok_or_else(|| anyhow!("no such scheduled message"))?;
    let raw: Value = serde_json::from_slice(&raw.unwrap_or_default())?;
    raw.get("_draft")
        .cloned()
        .ok_or_else(|| anyhow!("no such scheduled message"))
}

async fn changed(sl: &Arc<Sl>, answer: &Value) -> Result<String> {
    let draft = answer
        .get("draft")
        .ok_or_else(|| anyhow!("Slack didn't say what was scheduled"))?;
    let id = draft
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !keep(sl, draft)? {
        bail!("Slack didn't keep it scheduled");
    }
    retitle(sl)?;
    sl.announce(SCHEDULED, &id).await;
    sl.chat_changed(SCHEDULED).await;
    wake_after_soonest(sl);
    Ok(id)
}

pub(super) async fn schedule(
    sl: &Arc<Sl>,
    chat: &str,
    parent: &str,
    text: &str,
    at: i64,
) -> Result<String> {
    if at <= unix_now() {
        bail!("that time has passed");
    }
    if chat.starts_with('~') {
        bail!("pick a chat to send it to");
    }
    let blocks = rich::blocks(&text::write(text, &sl.channels()));
    let mut destination = json!({"channel_id": chat});
    if !parent.is_empty() {
        destination["thread_ts"] = json!(parent);
    }
    create(sl, &blocks, &json!([destination]), at).await
}

async fn create(sl: &Arc<Sl>, blocks: &Value, destinations: &Value, at: i64) -> Result<String> {
    let (blocks, destinations) = (blocks.to_string(), destinations.to_string());
    let (at, client) = (at.to_string(), new_id());
    let form = [
        ("blocks", blocks.as_str()),
        ("destinations", destinations.as_str()),
        ("date_scheduled", at.as_str()),
        ("client_msg_id", client.as_str()),
        ("file_ids", "[]"),
        ("is_from_composer", "true"),
    ];
    let answer = sl.api()?.call("drafts.create", &form).await?;
    changed(sl, &answer).await
}

async fn update(sl: &Arc<Sl>, draft: &Value, blocks: &Value, at: i64) -> Result<()> {
    let text = |key: &str| {
        draft
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let (blocks, destinations, files) = (
        blocks.to_string(),
        draft["destinations"].to_string(),
        draft["file_ids"].to_string(),
    );
    let (id, last, at) = (text("id"), padded(&text("last_updated_ts")), at.to_string());
    let form = [
        ("draft_id", id.as_str()),
        ("blocks", blocks.as_str()),
        ("destinations", destinations.as_str()),
        ("date_scheduled", at.as_str()),
        ("client_last_updated_ts", last.as_str()),
        ("file_ids", files.as_str()),
        ("is_from_composer", "true"),
    ];
    let answer = sl.api()?.call("drafts.update", &form).await?;
    changed(sl, &answer).await.map(|_| ())
}

async fn drop_draft(sl: &Arc<Sl>, draft: &Value) -> Result<()> {
    let id = draft
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let last = padded(
        draft
            .get("last_updated_ts")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    sl.api()?
        .call(
            "drafts.delete",
            &[
                ("draft_id", id.as_str()),
                ("client_last_updated_ts", last.as_str()),
            ],
        )
        .await?;
    if sl.store.delete_message(SCHEDULED, &id)?
        && let Some(bus) = sl.bus.get()
    {
        bus.deleted(SCHEDULED, &id).await;
    }
    retitle(sl)?;
    sl.chat_changed(SCHEDULED).await;
    wake_after_soonest(sl);
    Ok(())
}

pub(super) async fn reschedule(sl: &Arc<Sl>, id: &str, at: i64) -> Result<()> {
    let draft = draft_of(sl, id)?;
    let now = unix_now();
    if at > now {
        return update(sl, &draft, &draft["blocks"], at).await;
    }
    let goes = draft
        .get("date_scheduled")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if (now - whole_secs(AFTER_SENDING)..=now + whole_secs(ABOUT_TO_GO)).contains(&goes) {
        bail!("it's being sent already");
    }
    if draft["file_ids"]
        .as_array()
        .is_some_and(|files| !files.is_empty())
    {
        bail!("its files can't be sent now from here; change its time, or send it in Slack");
    }
    send_now(sl, id, &draft, goes, now).await
}

fn origin_of(sl: &Sl, id: &str) -> Result<(String, String)> {
    let (raw, _) = sl
        .store
        .raw(SCHEDULED, id)?
        .ok_or_else(|| anyhow!("no such scheduled message"))?;
    let raw: Value = serde_json::from_slice(&raw.unwrap_or_default())?;
    let field = |key: &str| {
        raw.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    Ok((field("_origin"), field("_parent")))
}

async fn send_now(sl: &Arc<Sl>, id: &str, draft: &Value, goes: i64, now: i64) -> Result<()> {
    let (chat, parent) = origin_of(sl, id)?;
    let broadcast = draft
        .pointer("/destinations/0/broadcast")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let words = sl
        .store
        .message(SCHEDULED, id)?
        .map(|row| row.text)
        .unwrap_or_default();
    let blocks = draft["blocks"].to_string();
    let mut form = vec![
        ("channel", chat.as_str()),
        ("blocks", blocks.as_str()),
        ("text", words.as_str()),
        ("unfurl_links", "true"),
    ];
    if !parent.is_empty() {
        form.push(("thread_ts", parent.as_str()));
        if broadcast {
            form.push(("reply_broadcast", "true"));
        }
    }
    drop_draft(sl, draft).await?;
    let sent = match sl.api()?.call("chat.postMessage", &form).await {
        Ok(sent) => sent,
        Err(e) => {
            return Err(put_back(
                sl,
                draft,
                e,
                goes.max(now + whole_secs(PUT_BACK_FOR)),
                &words,
            )
            .await);
        }
    };
    keep_sent(sl, &chat, &parent, &sent).await
}

async fn put_back(
    sl: &Arc<Sl>,
    draft: &Value,
    error: anyhow::Error,
    back: i64,
    words: &str,
) -> anyhow::Error {
    match create(sl, &draft["blocks"], &draft["destinations"], back).await {
        Ok(_) => error.context("it couldn't be sent now, so it stays scheduled"),
        Err(again) => {
            warn!("scheduling again what couldn't be sent: {again:#}");
            error.context(format!(
                "it couldn't be sent, and is no longer scheduled: \"{words}\""
            ))
        }
    }
}

async fn keep_sent(sl: &Arc<Sl>, chat: &str, parent: &str, sent: &Value) -> Result<()> {
    let Some(message) = sent.get("message") else {
        return Ok(());
    };
    let mut message = message.clone();
    if message.get("ts").is_none() {
        message["ts"] = sent.get("ts").cloned().unwrap_or(Value::Null);
    }
    if !parent.is_empty() && message.get("thread_ts").is_none() {
        message["thread_ts"] = json!(parent);
    }
    if let Some((incoming, true)) = sync::keep(sl, chat, &message, true)? {
        sl.announce(chat, &incoming.id).await;
    }
    Ok(())
}

pub(super) async fn edit(sl: &Arc<Sl>, id: &str, words: &str) -> Result<()> {
    let draft = draft_of(sl, id)?;
    let at = draft
        .get("date_scheduled")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let blocks = rich::blocks(&text::write(words, &sl.channels()));
    update(sl, &draft, &blocks, at).await
}

pub(super) async fn delete(sl: &Arc<Sl>, id: &str) -> Result<()> {
    let draft = draft_of(sl, id)?;
    drop_draft(sl, &draft).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn draft(id: &str, at: i64, sent: bool) -> Value {
        json!({"id": id, "date_created": 1, "last_updated_ts": "1795038700.928637", "is_sent": sent, "is_deleted": false,
            "date_scheduled": at, "file_ids": [], "client_msg_id": "x",
            "blocks": [{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [
                {"type": "text", "text": "standup "}, {"type": "text", "text": "notes", "style": {"bold": true}}]}]}],
            "destinations": [{"channel_id": "C1", "thread_ts": "100.000001", "user_ids": ["U_ME"]}]})
    }

    #[test]
    fn a_scheduled_draft_and_what_is_kept_of_it() {
        assert_eq!(
            scheduled_of(&draft("Dr1", 500, false)),
            Some(("Dr1".into(), "C1".into(), "100.000001".into(), 500))
        );
        assert_eq!(scheduled_of(&draft("Dr1", 500, true)), None);
        assert_eq!(scheduled_of(&draft("Dr1", 0, false)), None);
        assert_eq!(padded("1795038700.928637"), "1795038700.9286370");
        assert_eq!(padded("1795038700"), "1795038700.0000000");
        let id = new_id();
        assert_eq!((id.len(), &id[14..15]), (36, "4"));
        assert_ne!(id, new_id());
    }

    #[tokio::test]
    async fn a_scheduled_message_with_files_is_kept_rather_than_sent_now_without_them() {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        let mut with_file = draft("Dr1", 500, false);
        with_file["file_ids"] = json!(["F1"]);
        assert!(keep(&sl, &with_file).unwrap());
        let refused = reschedule(&sl, "Dr1", 0).await.unwrap_err();
        assert!(refused.to_string().contains("files"), "{refused:#}");
        assert_eq!(draft_of(&sl, "Dr1").unwrap()["file_ids"], json!(["F1"]));
    }

    #[tokio::test]
    async fn the_scheduled_row_lists_and_reads_its_drafts() {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        sync::listed_elsewhere(&sl).unwrap();
        sync::describe(
            &sl,
            &json!({"id": "C1", "name": "general", "is_member": true, "created": 10}),
        )
        .unwrap();
        assert!(
            sl.store
                .chats(10, "")
                .unwrap()
                .iter()
                .all(|chat| chat.id != SCHEDULED),
            "nothing scheduled: not listed"
        );
        assert!(keep(&sl, &draft("Dr1", 5000, false)).unwrap());
        assert!(!keep(&sl, &draft("Dr2", 5000, true)).unwrap());
        retitle(&sl).unwrap();
        let chat = sl.store.chat(SCHEDULED).unwrap().unwrap();
        assert_eq!(
            (chat.ts, chat.last.as_str(), chat.kind.as_str(), chat.unread),
            (5000, "standup *notes*", "scheduled", 0)
        );
        let mut row = sl.store.messages(SCHEDULED, 0, 10).unwrap().remove(0);
        sl.dress_in(SCHEDULED, &mut row);
        assert_eq!(
            (
                row.id.as_str(),
                row.scheduled,
                row.origin.as_str(),
                row.origin_name.as_str()
            ),
            ("Dr1", 5000, "C1", "general")
        );
        assert_eq!(
            (row.parent.as_str(), row.text.as_str(), row.me),
            ("100.000001", "standup *notes*", true)
        );
        assert_eq!(
            draft_of(&sl, "Dr1").unwrap()["last_updated_ts"],
            "1795038700.928637"
        );
        assert_eq!(
            draft_of(&sl, "Dr1").unwrap()["destinations"],
            json!([{"channel_id": "C1", "thread_ts": "100.000001"}])
        );
        assert_eq!(sl.store.keep_only(SCHEDULED, &[]).unwrap(), ["Dr1"]);
        retitle(&sl).unwrap();
        assert_eq!(sl.store.chat(SCHEDULED).unwrap().unwrap().ts, 0);
    }
}
