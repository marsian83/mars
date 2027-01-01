use std::future::Future;
use std::sync::Arc;

use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore_binary::JidExt;

use super::{account_events, chat_events, history, receipts};
use crate::whatsapp::{Wa, calls, presence};

pub(in crate::whatsapp) const KINDS: &[EventKind] = &[
    EventKind::MuteUpdate,
    EventKind::ArchiveUpdate,
    EventKind::UnarchiveChatsSettingUpdate,
    EventKind::ContactUpdate,
    EventKind::MarkChatAsReadUpdate,
    EventKind::PinUpdate,
    EventKind::DeleteChatUpdate,
    EventKind::Receipt,
    EventKind::HistorySync,
    EventKind::GroupUpdate,
    EventKind::PictureUpdate,
    EventKind::PairSuccess,
    EventKind::Disconnected,
    EventKind::TemporaryBan,
    EventKind::ClientOutdated,
    EventKind::StreamReplaced,
    EventKind::IncomingCall,
    EventKind::MissedCall,
    EventKind::CallEndedElsewhere,
    EventKind::ChatPresence,
    EventKind::Presence,
    EventKind::DeleteMessageForMeUpdate,
    EventKind::UndecryptableMessage,
    EventKind::StarUpdate,
    EventKind::UserStatusMuteUpdate,
];

pub(in crate::whatsapp) async fn on_event(wa: &Arc<Wa>, client: &Arc<Client>, event: &Event) {
    if let Some(chat) = changed_chat(wa, client, event).await {
        wa.changed(&chat).await;
    }
}

async fn changed_chat(wa: &Arc<Wa>, client: &Arc<Client>, event: &Event) -> Option<String> {
    match event {
        Event::MuteUpdate(update) => chat_events::on_mute(wa, client, update).await,
        Event::ArchiveUpdate(update) => chat_events::on_archive(wa, client, update).await,
        Event::UnarchiveChatsSettingUpdate(update) => {
            account_events::on_unarchives(wa, update.unarchive_chats);
            None
        }
        Event::ContactUpdate(update) => chat_events::on_contact(wa, client, update).await,
        Event::MarkChatAsReadUpdate(update) if update.action.read == Some(true) => {
            chat_events::on_read(wa, client, update).await
        }
        Event::MarkChatAsReadUpdate(update) if update.action.read == Some(false) => {
            chat_events::on_unread(wa, client, update).await
        }
        Event::PinUpdate(update) => chat_events::on_pin(wa, client, update).await,
        Event::DeleteChatUpdate(update) => {
            nothing(chat_events::on_delete_chat(wa, client, update)).await
        }
        Event::Receipt(receipt) if receipt.source.chat.is_status_broadcast() => {
            nothing(receipts::on_status_receipt(wa, client, receipt)).await
        }
        Event::Receipt(receipt) => receipts::on_receipt(wa, client, receipt).await,
        Event::HistorySync(lazy) => nothing(history::on_sync(wa, client, lazy)).await,
        Event::GroupUpdate(update) => chat_events::on_group(wa, update).await,
        Event::PictureUpdate(update) => nothing(chat_events::on_picture(wa, client, update)).await,
        Event::PairSuccess(_) => nothing(account_events::on_paired(wa)).await,
        Event::Disconnected(why) => nothing(account_events::on_disconnected(wa, client, why)).await,
        Event::TemporaryBan(ban) => nothing(account_events::on_temporary_ban(ban)).await,
        Event::ClientOutdated(_) => nothing(account_events::on_client_outdated()).await,
        Event::IncomingCall(_) | Event::MissedCall(_) | Event::CallEndedElsewhere(_) => {
            nothing(calls::on_event(wa, client, event)).await
        }
        Event::ChatPresence(update) => nothing(presence::on_activity(wa, client, update)).await,
        Event::Presence(update) => nothing(presence::on_presence(wa, client, update)).await,
        Event::StarUpdate(update) => nothing(chat_events::on_star(wa, client, update)).await,
        Event::UndecryptableMessage(lost) => {
            nothing(chat_events::on_undecryptable(wa, client, lost)).await
        }
        Event::DeleteMessageForMeUpdate(update) => {
            nothing(chat_events::on_delete_for_me(wa, client, update)).await
        }
        Event::UserStatusMuteUpdate(update) => {
            nothing(chat_events::on_status_mute(wa, client, update)).await
        }
        Event::StreamReplaced(_) => account_events::on_stream_replaced(),
        _ => None,
    }
}

async fn nothing(work: impl Future<Output = ()>) -> Option<String> {
    work.await;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_handled_is_asked_for() {
        let code = include_str!("event.rs");
        let handling = code.split("#[cfg(test)]").next().unwrap();
        let asked: Vec<String> = KINDS.iter().map(|kind| format!("{kind:?}")).collect();
        let handled: Vec<&str> = handling
            .split(" Event::")
            .skip(1)
            .filter_map(|rest| rest.split('(').next())
            .collect();
        assert!(handled.contains(&"UserStatusMuteUpdate"));
        for name in handled {
            assert!(asked.iter().any(|kind| kind == name), "{name}");
        }
    }
}
