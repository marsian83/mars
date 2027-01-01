use crate::clock::unix_now;
use anyhow::{Result, anyhow, bail};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::{EditRequest, RevokeType};

use super::{Wa, incoming, is_group, mentions, send_in};
use crate::clock::whole_secs;
use crate::store::{Message, Shown, status};
use std::time::Duration;

const EDIT_FOR: Duration = Duration::from_mins(15);

fn local_only(id: &str) -> bool {
    id.starts_with("call-")
}

fn found(wa: &Wa, chat: &str, message: &str) -> Result<Shown> {
    wa.store
        .message(chat, message)?
        .ok_or_else(|| anyhow!("no such message"))
}

pub(super) fn content(wa: &Wa, chat: &str, shown: &Shown) -> Result<wa::Message> {
    let raw = wa.store.raw(chat, &shown.id)?.and_then(|(raw, _)| raw);
    Ok(raw
        .and_then(|raw| codec::message_decode(&raw).ok())
        .unwrap_or_else(|| wa::Message::text(shown.text.clone())))
}

pub(super) async fn edit(wa: &Wa, chat: &str, message: &str, text: &str) -> Result<()> {
    let jid: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let client = wa.client()?;
    let target = found(wa, chat, message)?;
    if !target.me || target.kind != "text" {
        bail!("only your own text messages can be changed");
    }
    if unix_now() - target.ts > whole_secs(EDIT_FOR) {
        bail!("too late to change it: WhatsApp allows 15 minutes");
    }
    if text.trim().is_empty() {
        bail!("nothing to change it to");
    }
    let mut changed = content(wa, chat, &target)?;
    match changed.extended_text_message.as_option_mut() {
        Some(extended) => extended.text = Some(text.to_string()),
        None => changed = wa::Message::text(text),
    }
    if let Some(extended) = changed.extended_text_message.as_option_mut()
        && let Some(context) = extended.context_info.as_option_mut()
    {
        context.mentioned_jid.clear();
        context.non_jid_mentions = None;
    }
    mentions::mark(client, &jid, &mut changed, text).await;
    let id = MessageId::new(message).map_err(|e| anyhow!("{e}"))?;
    let to = MessageRef::new(&jid, id, None, true).map_err(|e| anyhow!("{e}"))?;
    let raw = codec::message_to_vec(&changed);
    client
        .edit_message(EditRequest::new(to, changed))
        .await
        .map_err(|e| anyhow!("{e}"))?;
    wa.store.edit_message(chat, message, text)?;
    wa.store.set_raw(chat, message, &raw)?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, message)) {
        bus.message(chat, shown).await;
    }
    Ok(())
}

pub(super) async fn delete(wa: &Wa, chat: &str, message: &str, everyone: bool) -> Result<()> {
    let target = found(wa, chat, message)?;
    if everyone && target.kind == "deleted" {
        bail!("it is deleted already");
    }
    if !local_only(message) {
        let jid: Jid = chat
            .parse()
            .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
        let client = wa.client()?;
        let sender: Option<Jid> = if target.me {
            None
        } else {
            target.sender.parse().ok()
        };
        if everyone {
            let kind = match (&sender, is_group(chat)) {
                (None, _) => RevokeType::Sender,
                (Some(sender), true) => RevokeType::Admin {
                    original_sender: sender.clone(),
                },
                (Some(_), false) => bail!("someone else's message can only be deleted for you"),
            };
            client
                .revoke_message_raw(jid, message, kind)
                .await
                .map_err(|e| anyhow!("{e}"))?;
        } else {
            let id = MessageId::new(message).map_err(|e| anyhow!("{e}"))?;
            let to = MessageRef::new(&jid, id, sender.as_ref(), target.me)
                .map_err(|e| anyhow!("{e}"))?;
            client
                .chat_actions()
                .delete_message_for_me(&to, true, Some(target.ts))
                .await
                .map_err(|e| anyhow!("{e}"))?;
        }
    }
    if everyone && !local_only(message) {
        revoked(wa, chat, message).await;
    } else {
        gone(wa, chat, message).await;
    }
    Ok(())
}

pub(super) async fn revoked(wa: &Wa, chat: &str, message: &str) {
    if wa.store.revoke_message(chat, message).unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, message))
    {
        bus.message(chat, shown).await;
    }
}

pub(super) async fn gone(wa: &Wa, chat: &str, message: &str) {
    if wa.store.delete_message(chat, message).unwrap_or(false)
        && let Some(bus) = wa.bus()
    {
        bus.deleted(chat, message).await;
        bus.chat_changed(chat).await;
    }
}

fn forwarded(mut message: wa::Message) -> Result<wa::Message> {
    let mut context = wa::ContextInfo::default();
    context.is_forwarded = Some(true);
    context.forwarding_score = Some(1);
    if let Some(text) = message.conversation.take() {
        return Ok(wa::Message::text_with_context(text, context));
    }
    macro_rules! mark {
        ($($part:ident),*) => {
            $(if let Some(part) = message.$part.as_option_mut() {
                *part.context_info.get_or_insert_default() = context;
                return Ok(message);
            })*
        };
    }
    mark!(
        extended_text_message,
        image_message,
        video_message,
        audio_message,
        document_message,
        sticker_message
    );
    bail!("this kind of message can't be forwarded from here yet")
}

pub(super) async fn forward(wa: &Wa, chat: &str, message: &str, to: &str) -> Result<String> {
    let jid: Jid = to.parse().map_err(|e| anyhow!("bad chat id {to}: {e}"))?;
    let client = wa.client()?;
    let original = found(wa, chat, message)?;
    if local_only(message) || original.kind == "deleted" {
        bail!("there is nothing to forward in that");
    }
    let outgoing = forwarded(content(wa, chat, &original)?.into_base_message())?;
    let (kind, text) =
        incoming::summary(&outgoing).ok_or_else(|| anyhow!("nothing to forward in that"))?;
    let raw = codec::message_to_vec(&outgoing);
    let sent = send_in(wa, client, to, jid, outgoing).await?;
    let id = sent.message_id.to_string();
    let stored = Message {
        chat: to,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts: unix_now(),
        kind,
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(stored, is_group(to), true)?;
    if !original.media.is_empty() {
        wa.store.set_media(to, &id, &original.media)?;
    }
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(to, &id)) {
        bus.message(to, shown).await;
    }
    wa.notes.forget(to).await;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards() {
        let text = forwarded(wa::Message::text("hi")).unwrap();
        let extended = text.extended_text_message.as_option().unwrap();
        assert_eq!(extended.text.as_deref(), Some("hi"));
        assert_eq!(
            extended.context_info.as_option().unwrap().is_forwarded,
            Some(true)
        );

        let mut image = wa::message::ImageMessage::default();
        image.caption = Some("the hills".to_string());
        let mut quoted = wa::ContextInfo::default();
        quoted.stanza_id = Some("an older message".to_string());
        *image.context_info.get_or_insert_default() = quoted;
        let mut photo = wa::Message::default();
        *photo.image_message.get_or_insert_default() = image;
        let photo = forwarded(photo).unwrap();
        let context = photo
            .image_message
            .as_option()
            .unwrap()
            .context_info
            .as_option()
            .unwrap();
        assert_eq!(
            (context.is_forwarded, context.stanza_id.as_deref()),
            (Some(true), None)
        );

        assert!(forwarded(wa::Message::default()).is_err());
        assert!(local_only("call-1") && !local_only("3EB0"));
    }
}
