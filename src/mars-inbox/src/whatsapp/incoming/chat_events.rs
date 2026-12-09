use crate::clock::unix_now;
use std::sync::Arc;

use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::events::{
    ArchiveUpdate, ContactUpdate, DeleteChatUpdate, DeleteMessageForMeUpdate, GroupUpdate,
    MarkChatAsReadUpdate, MuteUpdate, PictureUpdate, PinUpdate, StarUpdate, UnavailableType,
    UndecryptableMessage, UserStatusMuteUpdate,
};
use whatsapp_rust::wacore::stanza::groups::GroupNotificationAction;

use super::keep::on_unavailable;
use super::mute::mute_ms;
use crate::store::ChatFacts;
use crate::whatsapp::{Wa, actions, info, is_group, media, pins, stories};

pub(super) async fn on_mute(wa: &Wa, client: &Client, update: &MuteUpdate) -> Option<String> {
    let muted = mute_ms(
        update.action.muted == Some(true),
        update.action.mute_end_timestamp,
    );
    let chat = wa.canon(client, &update.jid).await;
    wa.store
        .describe_chat(&chat, is_group(&chat), ChatFacts::muted_until(muted))
        .ok();
    Some(chat)
}

pub(super) async fn on_archive(wa: &Wa, client: &Client, update: &ArchiveUpdate) -> Option<String> {
    let chat = wa.canon(client, &update.jid).await;
    wa.store
        .describe_chat(
            &chat,
            is_group(&chat),
            ChatFacts {
                archived: update.action.archived,
                ..ChatFacts::default()
            },
        )
        .ok();
    Some(chat)
}

pub(super) async fn on_contact(wa: &Wa, client: &Client, update: &ContactUpdate) -> Option<String> {
    let name = update
        .action
        .full_name
        .as_deref()
        .or(update.action.first_name.as_deref())?;
    let primary = update.jid.to_non_ad_string();
    for id in [
        Some(primary.as_str()),
        update.action.lid_jid.as_deref(),
        update.action.pn_jid.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        wa.store.set_person(id, Some(name), None).ok();
    }
    let chat = wa.canon(client, &update.jid).await;
    merge_number_chat(wa, update, &primary, &chat);
    if update.from_full_sync {
        return None;
    }
    Some(chat)
}

fn merge_number_chat(wa: &Wa, update: &ContactUpdate, primary: &str, chat: &str) {
    let ids = [
        Some(primary),
        Some(chat),
        update.action.lid_jid.as_deref(),
        update.action.pn_jid.as_deref(),
    ];
    let lid = ids.iter().flatten().find(|id| id.ends_with("@lid"));
    let pn = ids
        .iter()
        .flatten()
        .find(|id| id.ends_with("@s.whatsapp.net"));
    if let (Some(lid), Some(pn)) = (lid, pn) {
        wa.store.merge_chat(pn, lid).ok();
    }
}

pub(super) async fn on_read(
    wa: &Wa,
    client: &Client,
    update: &MarkChatAsReadUpdate,
) -> Option<String> {
    let chat = wa.canon(client, &update.jid).await;
    wa.store.set_read(&chat).ok();
    wa.notes.forget(&chat).await;
    Some(chat)
}

pub(super) async fn on_unread(
    wa: &Wa,
    client: &Client,
    update: &MarkChatAsReadUpdate,
) -> Option<String> {
    let chat = wa.canon(client, &update.jid).await;
    wa.store.set_marked(&chat, is_group(&chat), true).ok();
    Some(chat)
}

pub(super) async fn on_pin(wa: &Wa, client: &Client, update: &PinUpdate) -> Option<String> {
    let chat = wa.canon(client, &update.jid).await;
    let since = if update.action.pinned == Some(true) {
        update.timestamp.timestamp()
    } else {
        0
    };
    wa.store.set_pinned(&chat, is_group(&chat), since).ok();
    Some(chat)
}

pub(super) async fn on_delete_chat(wa: &Wa, client: &Client, update: &DeleteChatUpdate) {
    let chat = wa.canon(client, &update.jid).await;
    wa.store.delete_chat(&chat).ok();
    wa.notes.forget(&chat).await;
    if let Some(bus) = wa.bus() {
        bus.history("").await;
        bus.unread_changed().await;
    }
}

pub(super) async fn on_group(wa: &Wa, update: &GroupUpdate) -> Option<String> {
    let chat = update.group_jid.to_string();
    match update.action.as_ref() {
        GroupNotificationAction::Subject { subject, .. } => {
            wa.store
                .describe_chat(&chat, true, ChatFacts::named(Some(subject)))
                .ok();
            Some(chat)
        }
        GroupNotificationAction::Ephemeral { expiration, .. } => {
            if wa.store.expiration(&chat) == *expiration {
                return None;
            }
            wa.store.set_expiration(&chat, true, *expiration).ok();
            let text = info::timer_notice("Someone", *expiration);
            let id = info::notice_id("timer");
            pins::tell(wa, &chat, &id, unix_now(), &text).await;
            None
        }
        _ => None,
    }
}

pub(super) async fn on_picture(wa: &Arc<Wa>, client: &Arc<Client>, update: &PictureUpdate) {
    let chat = wa.canon(client, &update.jid).await;
    media::forget_picture(&wa.pictures, &chat);
    let (wa, client) = (Arc::clone(wa), Arc::clone(client));
    tokio::spawn(async move {
        if let Ok(jid) = chat.parse::<Jid>() {
            media::picture(&wa, &client, &jid).await;
            wa.changed(&chat).await;
        }
    });
}

pub(super) async fn on_star(wa: &Wa, client: &Client, update: &StarUpdate) {
    let chat = wa.canon(client, &update.chat_jid).await;
    let starred = update.action.starred == Some(true);
    if wa
        .store
        .set_starred(&chat, &update.message_id, starred)
        .unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) =
            (wa.bus(), wa.store.message(&chat, &update.message_id))
    {
        bus.message(&chat, shown).await;
    }
}

pub(super) async fn on_undecryptable(
    wa: &Arc<Wa>,
    client: &Arc<Client>,
    lost: &UndecryptableMessage,
) {
    if lost.is_unavailable && matches!(lost.unavailable_type, UnavailableType::ViewOnce) {
        on_unavailable(wa, client, &lost.info).await;
    }
}

pub(super) async fn on_delete_for_me(wa: &Wa, client: &Client, update: &DeleteMessageForMeUpdate) {
    let chat = wa.canon(client, &update.chat_jid).await;
    actions::gone(wa, &chat, &update.message_id).await;
}

pub(super) async fn on_status_mute(wa: &Wa, client: &Client, update: &UserStatusMuteUpdate) {
    let ids = stories::ids_of(client, &update.jid).await;
    stories::set_muted(wa, &ids, update.muted);
}
