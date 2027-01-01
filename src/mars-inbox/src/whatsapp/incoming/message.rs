use std::sync::Arc;

use whatsapp_rust::prelude::*;
use whatsapp_rust::types::message::MessageSource;
use whatsapp_rust::wacore_binary::JidExt;

use super::album;
use super::identity::{chat_id, sender_name};
use super::keep::{Arrival, Speaker, announce, is_fresh, keep, silenced};
use super::protocol::on_protocol;
use super::summary::summary;
use crate::clock::whole_secs;
use crate::whatsapp::polls::Ballot;
use crate::whatsapp::{Wa, info, kept, pins, polls, stories};

struct Heard<'a> {
    ctx: &'a MessageContext,
    chat: &'a str,
    sender: &'a str,
    fresh: bool,
}

impl Heard<'_> {
    fn source(&self) -> &MessageSource {
        &self.ctx.info.source
    }

    fn who(&self, wa: &Wa) -> String {
        let source = self.source();
        if source.is_from_me {
            "You".to_string()
        } else {
            self.sender_name(wa)
        }
    }

    fn sender_name(&self, wa: &Wa) -> String {
        sender_name(
            wa,
            self.sender,
            self.ctx.info.push_name.as_str(),
            self.source().is_group,
        )
    }
}

pub(in crate::whatsapp) async fn on_message(wa: &Arc<Wa>, ctx: MessageContext) {
    let source = &ctx.info.source;
    if source.chat.is_status_broadcast() {
        return stories::on_post(wa, &ctx.info, &ctx.message).await;
    }
    if !kept(&source.chat) {
        return;
    }
    let chat = chat_id(wa, &ctx.client, source).await;
    let sender = source.sender.to_non_ad_string();
    note_alias(wa, source, &sender);
    let heard = Heard {
        ctx: &ctx,
        chat: &chat,
        sender: &sender,
        fresh: is_fresh(ctx.info.timestamp.timestamp()),
    };
    if !on_special(wa, &heard).await {
        on_ordinary(wa, &heard).await;
    }
}

fn note_alias(wa: &Wa, source: &MessageSource, sender: &str) {
    if let Some(alt) = source
        .sender_alt
        .as_ref()
        .filter(|alt| alt.is_pn() && source.sender.is_lid())
    {
        wa.store.set_alias(&alt.to_non_ad_string(), sender).ok();
    }
}

async fn on_special(wa: &Arc<Wa>, heard: &Heard<'_>) -> bool {
    let ctx = heard.ctx;
    let base = ctx.message.get_base_message();
    if let Some(protocol) = base.protocol_message.as_option() {
        on_protocol_message(wa, heard, protocol).await;
    } else if let Some(pin) = base.pin_in_chat_message.as_option() {
        on_pin(wa, heard, pin).await;
    } else if let Some(update) = base.poll_update_message.as_option() {
        let source = heard.source();
        let ballot = Ballot {
            voter: &source.sender,
            from_me: source.is_from_me,
            update,
            ts_ms: ctx.info.timestamp.timestamp_millis(),
        };
        polls::on_vote(wa, &ctx.client, heard.chat, &ballot).await;
    } else if let Some(reaction) = base.reaction_message.as_option() {
        on_reaction(wa, heard, reaction).await;
    } else {
        return false;
    }
    true
}

async fn on_ordinary(wa: &Arc<Wa>, heard: &Heard<'_>) {
    let ctx = heard.ctx;
    if let Some(seconds) = ctx.ephemeral_expiration {
        wa.store
            .set_expiration(heard.chat, heard.source().is_group, seconds)
            .ok();
    }
    let child = album::child(&ctx.message);
    let message = child.as_deref().unwrap_or(&ctx.message);
    let Some((kind, text)) = summary(message) else {
        return;
    };
    let arrival = Arrival {
        client: &ctx.client,
        info: &ctx.info,
        chat: heard.chat,
        content: message,
    };
    keep(wa, &arrival, kind, text).await;
}

async fn on_protocol_message(
    wa: &Arc<Wa>,
    heard: &Heard<'_>,
    protocol: &wa::message::ProtocolMessage,
) {
    use wa::message::protocol_message::Type;
    if protocol.r#type == Some(Type::EPHEMERAL_SETTING) {
        let who = heard.who(wa);
        let text = info::timer_notice(&who, protocol.ephemeral_expiration.unwrap_or(0));
        let empty = wa::Message::default();
        let arrival = Arrival {
            client: &heard.ctx.client,
            info: &heard.ctx.info,
            chat: heard.chat,
            content: &empty,
        };
        keep(wa, &arrival, "notice", text).await;
    }
    on_protocol(wa, heard.chat, &heard.ctx.info, protocol).await;
}

async fn on_pin(wa: &Wa, heard: &Heard<'_>, pin: &wa::message::PinInChatMessage) {
    use wa::message::pin_in_chat_message::Type;
    let ctx = heard.ctx;
    let Some(target) = pin.key.as_option().and_then(|key| key.id.as_deref()) else {
        return;
    };
    let ts = ctx.info.timestamp.timestamp();
    let who = heard.who(wa);
    let (until, said) = if pin.r#type == Some(Type::UNPIN_FOR_ALL) {
        (0, format!("{who} unpinned a message"))
    } else {
        let lasts = ctx
            .message
            .message_context_info
            .as_option()
            .and_then(|info| info.message_add_on_duration_in_secs)
            .map_or(whole_secs(pins::WEEK), i64::from);
        (ts + lasts, format!("{who} pinned a message"))
    };
    wa.store.set_pin(heard.chat, target, until, ts).ok();
    pins::tell(wa, heard.chat, ctx.info.id.as_ref(), ts, &said).await;
}

async fn on_reaction(wa: &Wa, heard: &Heard<'_>, reaction: &wa::message::ReactionMessage) {
    let source = heard.source();
    let emoji = reaction.text.as_deref().unwrap_or("");
    let Some(key) = reaction.key.as_option() else {
        return;
    };
    let Some(target) = key.id.as_deref() else {
        return;
    };
    let by = if source.is_from_me { "" } else { heard.sender };
    if wa
        .store
        .set_reaction(heard.chat, target, by, emoji)
        .unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(heard.chat, target))
    {
        bus.message(heard.chat, shown).await;
    }
    let to_mine = key.from_me == Some(true);
    if to_mine
        && !emoji.is_empty()
        && !source.is_from_me
        && heard.fresh
        && !wa.on_screen(heard.chat)
        && !silenced(wa, heard.chat)
    {
        let who = heard.sender_name(wa);
        let speaker = Speaker {
            name: &who,
            group: source.is_group,
        };
        let text = format!("Reacted {emoji} to your message");
        announce(wa, &heard.ctx.client, heard.chat, &speaker, text).await;
    }
}
