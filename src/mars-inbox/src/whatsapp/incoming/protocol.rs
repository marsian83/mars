use whatsapp_rust::prelude::*;
use whatsapp_rust::types::message::{EditAttribute, MessageSource};
use whatsapp_rust::wacore_binary::JidExt;

use super::summary::summary;
use crate::store::{Shown, Store};
use crate::whatsapp::{Wa, actions, is_group};

pub(super) async fn on_protocol(
    wa: &Wa,
    chat: &str,
    info: &MessageInfo,
    protocol: &wa::message::ProtocolMessage,
) {
    use wa::message::protocol_message::Type;
    if protocol.r#type == Some(Type::EPHEMERAL_SETTING) {
        wa.store
            .set_expiration(
                chat,
                is_group(chat),
                protocol.ephemeral_expiration.unwrap_or(0),
            )
            .ok();
        if let (Some(bus), Ok(Some(changed))) = (wa.bus(), wa.store.chat(chat)) {
            bus.chat_changed(&changed.id).await;
        }
        return;
    }
    let Some(target) = protocol.key.as_option().and_then(|key| key.id.as_deref()) else {
        return;
    };
    match protocol.r#type {
        Some(Type::REVOKE) => on_revoke(wa, chat, info, target).await,
        Some(Type::MESSAGE_EDIT) => on_edit(wa, chat, &info.source, target, protocol).await,
        _ => {}
    }
}

async fn on_revoke(wa: &Wa, chat: &str, info: &MessageInfo, target: &str) {
    let Ok(Some(was)) = wa.store.message(chat, target) else {
        return;
    };
    let by_admin = is_group(chat) && info.edit == EditAttribute::AdminRevoke;
    if by_admin || same_sender(&wa.store, &was, &info.source) {
        actions::revoked(wa, chat, target).await;
    }
}

async fn on_edit(
    wa: &Wa,
    chat: &str,
    source: &MessageSource,
    target: &str,
    protocol: &wa::message::ProtocolMessage,
) {
    let Some((_, text)) = protocol.edited_message.as_option().and_then(summary) else {
        return;
    };
    let Ok(Some(was)) = wa.store.message(chat, target) else {
        return;
    };
    if was.kind == "deleted" || !same_sender(&wa.store, &was, source) {
        return;
    }
    if wa.store.edit_message(chat, target, &text).unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, target))
    {
        bus.message(chat, shown).await;
    }
}

pub(in crate::whatsapp) fn same_sender(store: &Store, was: &Shown, source: &MessageSource) -> bool {
    let between_two = !source.chat.is_group() && !source.chat.is_status_broadcast();
    if was.me || source.is_from_me || between_two {
        return was.me == source.is_from_me;
    }
    let sender = source.sender.to_non_ad_string();
    was.sender == sender
        || source
            .sender_alt
            .as_ref()
            .is_some_and(|alt| was.sender == alt.to_non_ad_string())
        || store.other_id(&sender).is_some_and(|id| was.sender == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Message, status};

    const GROUP: &str = "1203630@g.us";
    const ALICE: &str = "111@lid";
    const BOB: &str = "222@lid";

    fn keep(wa: &Wa, chat: &str, sender: &str) {
        let message = Message {
            chat,
            id: "m1",
            sender,
            sender_name: "",
            from_me: sender.is_empty(),
            ts: 1,
            kind: "text",
            text: "hello",
            quoted: "",
            quoted_id: "",
            status: status::SENT,
            raw: None,
        };
        wa.store.add_message(message, is_group(chat), true).unwrap();
    }

    fn sent_by(chat: &str, sender: &str, edit: EditAttribute) -> MessageInfo {
        MessageInfo {
            source: MessageSource {
                chat: chat.parse().unwrap(),
                sender: sender.parse().unwrap(),
                is_group: is_group(chat),
                ..MessageSource::default()
            },
            edit,
            ..MessageInfo::default()
        }
    }

    async fn after_delete(wa: &Wa, chat: &str, info: &MessageInfo) -> String {
        let mut key = wa::MessageKey::default();
        key.id = Some("m1".to_string());
        let mut revoke = wa::message::ProtocolMessage::default();
        revoke.r#type = Some(wa::message::protocol_message::Type::REVOKE);
        revoke.key = MessageField::some(key);
        on_protocol(wa, chat, info, &revoke).await;
        wa.store.message(chat, "m1").unwrap().unwrap().kind
    }

    #[tokio::test]
    async fn only_the_sender_or_an_admin_deletes_a_group_message() {
        let (wa, dir) = Wa::for_tests("revoke-group");
        keep(&wa, GROUP, ALICE);
        let bob = sent_by(GROUP, BOB, EditAttribute::SenderRevoke);
        assert_eq!(after_delete(&wa, GROUP, &bob).await, "text");
        let admin = sent_by(GROUP, BOB, EditAttribute::AdminRevoke);
        assert_eq!(after_delete(&wa, GROUP, &admin).await, "deleted");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn a_sender_deletes_their_message_under_either_of_their_ids() {
        let (wa, dir) = Wa::for_tests("revoke-alias");
        keep(&wa, GROUP, "4911@s.whatsapp.net");
        wa.store.set_alias("4911@s.whatsapp.net", ALICE).unwrap();
        let alice = sent_by(GROUP, ALICE, EditAttribute::SenderRevoke);
        assert_eq!(after_delete(&wa, GROUP, &alice).await, "deleted");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn the_other_side_of_a_chat_cannot_delete_ours() {
        let (wa, dir) = Wa::for_tests("revoke-ours");
        keep(&wa, ALICE, "");
        let alice = sent_by(ALICE, ALICE, EditAttribute::AdminRevoke);
        assert_eq!(after_delete(&wa, ALICE, &alice).await, "text");
        std::fs::remove_dir_all(dir).ok();
    }
}
