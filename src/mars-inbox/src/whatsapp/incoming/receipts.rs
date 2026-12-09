use whatsapp_rust::Client;
use whatsapp_rust::types::events::Receipt;
use whatsapp_rust::types::presence::ReceiptType;

use crate::store::{ReceiptMark, status};
use crate::whatsapp::{Wa, is_group, mentions, stories};

struct Audience {
    group: bool,
    size: Option<usize>,
}

pub(super) async fn on_status_receipt(wa: &Wa, client: &Client, receipt: &Receipt) {
    let ids: Vec<String> = receipt
        .message_ids
        .iter()
        .map(ToString::to_string)
        .collect();
    match receipt.r#type {
        ReceiptType::ReadSelf | ReceiptType::PlayedSelf => {
            stories::seen_elsewhere(wa, &ids).await;
        }
        ReceiptType::Read | ReceiptType::Played | ReceiptType::Delivered
            if !receipt.source.is_from_me =>
        {
            let viewer = wa.canon(client, &receipt.source.sender).await;
            let what = status_of(&receipt.r#type);
            stories::saw_ours(wa, &viewer, &ids, what, receipt.timestamp.timestamp());
        }
        _ => {}
    }
}

pub(super) async fn on_receipt(wa: &Wa, client: &Client, receipt: &Receipt) -> Option<String> {
    let chat = wa.canon(client, &receipt.source.chat).await;
    match receipt.r#type {
        ReceiptType::ReadSelf => {
            wa.store.set_read(&chat).ok();
            wa.notes.forget(&chat).await;
            Some(chat)
        }
        ReceiptType::Delivered | ReceiptType::Read | ReceiptType::Played => {
            record(wa, receipt, &chat).await;
            None
        }
        _ => None,
    }
}

fn status_of(kind: &ReceiptType) -> u32 {
    match kind {
        ReceiptType::Delivered => status::DELIVERED,
        ReceiptType::Read => status::READ,
        _ => status::PLAYED,
    }
}

async fn record(wa: &Wa, receipt: &Receipt, chat: &str) {
    let group = is_group(chat);
    let who = if group {
        receipt.source.sender.to_non_ad_string()
    } else {
        chat.to_string()
    };
    let what = status_of(&receipt.r#type);
    let at = receipt.timestamp.timestamp();
    for id in &receipt.message_ids {
        wa.store
            .add_receipt(
                chat,
                id.as_ref(),
                ReceiptMark {
                    who: &who,
                    what,
                    ts: at,
                },
            )
            .ok();
    }
    let size = if group && what != status::DELIVERED {
        mentions::group_size(wa, chat).await
    } else {
        None
    };
    let audience = Audience { group, size };
    for id in &receipt.message_ids {
        let id = id.to_string();
        let reached = reached(wa, chat, &id, what, &audience);
        if wa.store.set_status(chat, &id, reached).unwrap_or(false)
            && let Some(bus) = wa.bus()
        {
            bus.status(chat, &id, reached).await;
        }
    }
}

fn reached(wa: &Wa, chat: &str, id: &str, what: u32, audience: &Audience) -> u32 {
    match what {
        status::DELIVERED => status::DELIVERED,
        _ if !audience.group => status::READ,
        _ => match audience.size {
            Some(size) if wa.store.readers(chat, id).unwrap_or(0) >= size => status::READ,
            _ => status::DELIVERED,
        },
    }
}
