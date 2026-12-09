use crate::clock::unix_now;
use anyhow::{Result, anyhow};
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::proto_helpers::{build_quote_context, build_quote_context_with_info};
use whatsapp_rust::waproto::codec;

use super::{LOOKUP, Wa, actions, is_group, links, mentions, send_in};
use crate::store::{self, Message, Shown, status};

struct Outgoing<'a> {
    chat: &'a str,
    to: &'a Jid,
    text: &'a str,
    reply_to: &'a str,
}

struct Draft {
    message: wa::Message,
    quoted: String,
    quoted_id: String,
    kept: Option<Vec<u8>>,
}

impl Draft {
    fn plain(text: &str) -> Self {
        Draft {
            message: wa::Message::text(text),
            quoted: String::new(),
            quoted_id: String::new(),
            kept: None,
        }
    }
}

pub(super) async fn send(
    wa: &Wa,
    chat: &str,
    text: &str,
    reply_to: &str,
    preview: bool,
) -> Result<String> {
    let to: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let client = wa.client()?;
    let outgoing = Outgoing {
        chat,
        to: &to,
        text,
        reply_to,
    };
    let mut draft = draft_of(wa, client, &outgoing)?;
    mentions::mark(client, &to, &mut draft.message, text).await;
    if preview {
        attach_preview(wa, client, text, &mut draft).await?;
    }
    let sent = send_in(wa, client, chat, to, draft.message).await?;
    let id = sent.message_id.to_string();
    let message = Message {
        chat,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts: unix_now(),
        kind: "text",
        text,
        quoted: &draft.quoted,
        quoted_id: &draft.quoted_id,
        status: status::SENT,
        raw: draft.kept.as_deref(),
    };
    wa.store.add_message(message, is_group(chat), true)?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    wa.notes.forget(chat).await;
    Ok(id)
}

fn draft_of(wa: &Wa, client: &Client, outgoing: &Outgoing<'_>) -> Result<Draft> {
    let original = wa.store.message(outgoing.chat, outgoing.reply_to)?;
    if outgoing.reply_to.is_empty() {
        return Ok(Draft::plain(outgoing.text));
    }
    if let Some(original) = original {
        return answer_in_chat(wa, client, &original, outgoing);
    }
    match wa.store.message(store::STATUS_CHAT, outgoing.reply_to)? {
        Some(post) => answer_status(wa, &post, outgoing),
        None => Ok(Draft::plain(outgoing.text)),
    }
}

fn answer_in_chat(
    wa: &Wa,
    client: &Client,
    original: &Shown,
    outgoing: &Outgoing<'_>,
) -> Result<Draft> {
    let content = actions::content(wa, outgoing.chat, original)?;
    let sender = if original.me {
        client
            .pn()
            .map(|jid| jid.to_non_ad_string())
            .unwrap_or_default()
    } else {
        original.sender.clone()
    };
    let answer = wa::Message::text_with_context(
        outgoing.text,
        build_quote_context(outgoing.reply_to, sender, &content),
    );
    Ok(Draft {
        kept: Some(codec::message_to_vec(&answer)),
        message: answer,
        quoted: store::preview(&original.text),
        quoted_id: outgoing.reply_to.to_string(),
    })
}

fn answer_status(wa: &Wa, post: &Shown, outgoing: &Outgoing<'_>) -> Result<Draft> {
    let content = actions::content(wa, store::STATUS_CHAT, post)?;
    let poster: Jid = post
        .sender
        .parse()
        .map_err(|e| anyhow!("bad status sender {}: {e}", post.sender))?;
    let status_chat: Jid = store::STATUS_CHAT.parse().map_err(|e| anyhow!("{e}"))?;
    let said = store::preview(&post.text);
    let quoted = if said.is_empty() {
        "Status".to_string()
    } else {
        format!("Status · {said}")
    };
    let answer = wa::Message::text_with_context(
        outgoing.text,
        build_quote_context_with_info(
            outgoing.reply_to,
            &poster,
            &status_chat,
            outgoing.to,
            &content,
        ),
    );
    Ok(Draft {
        kept: Some(codec::message_to_vec(&answer)),
        message: answer,
        quoted,
        quoted_id: outgoing.reply_to.to_string(),
    })
}

async fn attach_preview(wa: &Wa, client: &Client, text: &str, draft: &mut Draft) -> Result<()> {
    if let Some(url) = links::first_url(text)
        && let Ok(Some(made)) = tokio::time::timeout(LOOKUP, links::preview(wa, url)).await
    {
        links::attach(client, &mut draft.message, &made).await?;
        draft.kept = Some(codec::message_to_vec(&draft.message));
    }
    Ok(())
}
