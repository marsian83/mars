use crate::clock::unix_now;
use std::sync::Arc;

use log::error;
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::identity::{chat_id, sender_name};
use super::summary::{keeps, quoted};
use crate::clock::whole_secs;
use crate::store::{ChatFacts, Message, status};
use crate::whatsapp::{LOOKUP, Wa, kept, media, mentions};
use std::time::Duration;

const STALE_AFTER: Duration = Duration::from_mins(2);

pub(super) struct Arrival<'a> {
    pub(super) client: &'a Arc<Client>,
    pub(super) info: &'a MessageInfo,
    pub(super) chat: &'a str,
    pub(super) content: &'a wa::Message,
}

pub(super) struct Speaker<'a> {
    pub(super) name: &'a str,
    pub(super) group: bool,
}

pub(super) fn is_fresh(sent_at: i64) -> bool {
    unix_now() - sent_at <= whole_secs(STALE_AFTER)
}

struct Line<'a> {
    kind: &'static str,
    text: &'a str,
    raw: Option<&'a [u8]>,
}

pub(super) async fn keep(wa: &Arc<Wa>, arrival: &Arrival<'_>, kind: &'static str, text: String) {
    let Arrival {
        client,
        info,
        chat,
        content,
    } = *arrival;
    let source = &info.source;
    let sender = source.sender.to_non_ad_string();
    let fresh = is_fresh(info.timestamp.timestamp());
    let id = info.id.to_string();
    let raw = keeps(kind, content).then(|| codec::message_to_vec(content));
    let viewing = wa.on_screen(chat);
    let line = Line {
        kind,
        text: &text,
        raw: raw.as_deref(),
    };
    match add_message(wa, arrival, &sender, &id, &line) {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => return error!("storing a message: {e}"),
    }
    let for_you = !source.is_from_me && mentions::names_you(client, content, source.is_group);
    if for_you && !viewing {
        wa.store.set_mentioned(chat).ok();
    }
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    if kind == "notice" {
        return;
    }
    if source.is_from_me {
        wa.notes.forget(chat).await;
    }
    if raw.is_some() && fresh && media::fetch_unasked(content) {
        fetch_in_background(wa, chat, &id);
    }
    if source.is_from_me || !fresh || viewing || (wa.store.muted(chat) && !for_you) {
        return;
    }
    let who = sender_name(wa, &sender, info.push_name.as_str(), source.is_group);
    let speaker = Speaker {
        name: &who,
        group: source.is_group,
    };
    announce(
        wa,
        client,
        chat,
        &speaker,
        wa.store.named(&text, source.is_group),
    )
    .await;
}

fn add_message(
    wa: &Wa,
    arrival: &Arrival<'_>,
    sender: &str,
    id: &str,
    line: &Line<'_>,
) -> anyhow::Result<bool> {
    let info = arrival.info;
    let source = &info.source;
    let quoted = quoted(arrival.chat, arrival.content);
    let message = Message {
        chat: arrival.chat,
        id,
        sender,
        sender_name: info.push_name.as_str(),
        from_me: source.is_from_me,
        ts: info.timestamp.timestamp(),
        kind: line.kind,
        text: line.text,
        quoted: &quoted.1,
        quoted_id: &quoted.0,
        status: status::SENT,
        raw: line.raw,
    };
    wa.store.add_message(message, source.is_group, true)
}

fn fetch_in_background(wa: &Arc<Wa>, chat: &str, id: &str) {
    let (wa, chat, id) = (Arc::clone(wa), chat.to_string(), id.to_string());
    tokio::spawn(async move {
        media::fetch(&wa, &chat, &id, media::Ask::Unasked)
            .await
            .ok();
    });
}

pub(super) async fn on_unavailable(wa: &Arc<Wa>, client: &Arc<Client>, info: &MessageInfo) {
    if !kept(&info.source.chat) {
        return;
    }
    let chat = chat_id(wa, client, &info.source).await;
    let empty = wa::Message::default();
    let arrival = Arrival {
        client,
        info,
        chat: &chat,
        content: &empty,
    };
    keep(
        wa,
        &arrival,
        "once",
        "View-once message: open it on your phone".to_string(),
    )
    .await;
}

pub(super) async fn announce(
    wa: &Wa,
    client: &Client,
    chat: &str,
    speaker: &Speaker<'_>,
    text: String,
) {
    let Ok(jid) = chat.parse::<Jid>() else { return };
    let who = speaker.name;
    let (title, line, picture) = if speaker.group {
        let (name, picture) = tokio::join!(
            group_name(wa, client, &jid),
            media::picture(wa, client, &jid)
        );
        let first = who.split_whitespace().next().unwrap_or(who);
        (
            name.unwrap_or_else(|| "Group".to_string()),
            format!("{first}: {text}"),
            picture,
        )
    } else {
        (
            who.to_string(),
            text,
            media::picture(wa, client, &jid).await,
        )
    };
    wa.notes.show(chat, &title, line, picture.as_deref()).await;
}

async fn group_name(wa: &Wa, client: &Client, chat: &Jid) -> Option<String> {
    let id = chat.to_string();
    if let Some(name) = wa.store.group_name(&id) {
        return Some(name);
    }
    let meta = tokio::time::timeout(LOOKUP, client.groups().fetch_metadata(chat)).await;
    let name = meta.ok()?.ok()?.subject?;
    wa.store
        .describe_chat(&id, true, ChatFacts::named(Some(&name)))
        .ok();
    Some(name)
}
