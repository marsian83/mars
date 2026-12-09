#[macro_use]
mod names;
mod account;
mod addresses;
mod chat_list;
mod chats;
mod history;
mod messages;
mod migrations;
mod replies;
mod responses;
mod schema;
#[cfg(test)]
mod tests;
mod text;
mod types;

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use rusqlite::Connection;

pub(crate) use chats::ChatFacts;
pub(crate) use messages::Rewrite;
pub(crate) use names::{fallback_name, phone};
pub(crate) use replies::{Thread, ThreadSummary};
pub(crate) use responses::{ReceiptMark, Vote};
pub(crate) use text::{hex, labelled, preview};
pub(crate) use types::{Chat, ChatInfo, Message, Receipt, STATUS_CHAT, Shown, status};

pub(crate) struct Store {
    db: Mutex<Connection>,
    quiet_groups: AtomicBool,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}
