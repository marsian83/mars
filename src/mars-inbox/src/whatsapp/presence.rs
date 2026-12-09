//! Who is there: whether the person of the open chat is online, who is typing, and
//! telling them the same of us.
//!
//! WhatsApp tells a device about others only while it says it is online itself, and a
//! device that is online takes the messages' attention away from the phone. So we are
//! online exactly while a chat is on screen here, and never otherwise.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use log::warn;
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::events::{ChatPresenceUpdate, PresenceUpdate};
use whatsapp_rust::types::presence::{ChatActivity, PresenceStatus};

use super::{Wa, is_group};

/// How often we look whether the chat on screen is still on screen.
const LOOK_EVERY: Duration = Duration::from_secs(15);

/// Brings what WhatsApp knows of us in line with what is on screen right now: online and
/// asking after the chat's person while one is, away otherwise. One at a time, and each
/// looks at how things stand when its turn comes, so a quick there-and-back ends where
/// the shell ended.
pub async fn sync(wa: &Wa) {
    let _turn = wa.presence_turn.lock().await;
    let chat = {
        let viewing = wa.viewing.lock().unwrap();
        if viewing.1.elapsed() < super::VIEWING_FOR {
            viewing.0.clone()
        } else {
            String::new()
        }
    };
    let Ok(client) = wa.client() else { return };
    let was_online = *wa.online.lock().unwrap();
    if chat.is_empty() {
        if was_online {
            *wa.online.lock().unwrap() = false;
            if let Err(e) = client.presence().set_unavailable().await {
                warn!("presence: {e}");
            }
        }
        return;
    }
    if !was_online {
        if let Err(e) = client.presence().set_available().await {
            return warn!("presence: {e}");
        }
        *wa.online.lock().unwrap() = true;
    }
    if is_group(&chat) {
        return;
    }
    let asked = std::mem::replace(&mut *wa.watching.lock().unwrap(), chat.clone());
    if asked != chat || !was_online {
        if let Ok(jid) = chat.parse::<Jid>()
            && let Err(e) = client.presence().subscribe(jid).await
        {
            warn!("presence of {chat}: {e}");
        }
        if !asked.is_empty()
            && asked != chat
            && let Ok(old) = asked.parse::<Jid>()
        {
            let _ = client.presence().unsubscribe(&old).await;
        }
    }
}

/// A new connection starts out not online, whatever the last one was.
pub fn reset(wa: &Wa) {
    *wa.online.lock().unwrap() = false;
    wa.watching.lock().unwrap().clear();
}

/// Goes away once the shell has stopped saying a chat is on screen.
pub fn watch(wa: &Arc<Wa>) {
    let wa = wa.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if *wa.online.lock().unwrap() {
                sync(&wa).await;
            }
        }
    });
}

/// Tells the chat what we are doing: "typing", "recording", or "" for neither.
pub async fn typing(wa: &Wa, chat: &str, what: &str) -> Result<()> {
    let jid: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let client = wa.client()?;
    let state = match what {
        "typing" => ChatActivity::Typing,
        "recording" => ChatActivity::RecordingAudio,
        _ => ChatActivity::Idle,
    };
    client
        .chatstate()
        .send(&jid, state)
        .await
        .map_err(|e| anyhow!("{e}"))
}

/// Someone started typing or recording, or stopped.
pub async fn on_activity(wa: &Wa, client: &Client, update: &ChatPresenceUpdate) {
    if update.source.is_from_me {
        return;
    }
    let chat = wa.canon(client, &update.source.chat).await;
    let sender = wa.canon(client, &update.source.sender).await;
    let who = wa.store.name_of(&sender, "", true);
    let what = match update.state {
        ChatActivity::Typing => "typing",
        ChatActivity::RecordingAudio => "recording",
        _ => "",
    };
    if let Some(bus) = wa.bus() {
        bus.activity(&chat, &who, what).await;
    }
}

/// The person we asked after came online or left.
pub async fn on_presence(wa: &Wa, client: &Client, update: &PresenceUpdate) {
    let chat = wa.canon(client, &update.from).await;
    let online = update.status == PresenceStatus::Available;
    let last_seen = update.last_seen.map_or(0, |at| at.timestamp());
    if let Some(bus) = wa.bus() {
        bus.presence(&chat, online, last_seen).await;
    }
}
