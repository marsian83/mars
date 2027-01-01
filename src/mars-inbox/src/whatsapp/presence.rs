use crate::bus::Activity;
use crate::lock::lock;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use log::warn;
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::events::{ChatPresenceUpdate, PresenceUpdate};
use whatsapp_rust::types::presence::{ChatActivity, PresenceStatus};

use super::{VIEWING_FOR, Wa, is_group, media};

const LOOK_EVERY: Duration = Duration::from_secs(15);

pub(super) async fn sync(wa: &Wa) {
    let _turn = wa.presence_turn.lock().await;
    let chat = {
        let viewing = lock(&wa.viewing);
        if viewing.1.elapsed() < VIEWING_FOR {
            viewing.0.clone()
        } else {
            String::new()
        }
    };
    let Ok(client) = wa.client() else { return };
    let was_online = *lock(&wa.online);
    if chat.is_empty() {
        if was_online {
            *lock(&wa.online) = false;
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
        *lock(&wa.online) = true;
    }
    if is_group(&chat) {
        return;
    }
    let asked = std::mem::replace(&mut *lock(&wa.watching), chat.clone());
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
            client.presence().unsubscribe(&old).await.ok();
        }
    }
}

pub(super) fn reset(wa: &Wa) {
    *lock(&wa.online) = false;
    lock(&wa.watching).clear();
}

pub(super) fn watch(wa: &Arc<Wa>) {
    let wa = Arc::clone(wa);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if *lock(&wa.online) {
                sync(&wa).await;
            }
        }
    });
}

pub(super) async fn typing(wa: &Wa, chat: &str, what: &str) -> Result<()> {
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

pub(super) async fn on_activity(wa: &Wa, client: &Client, update: &ChatPresenceUpdate) {
    if update.source.is_from_me {
        return;
    }
    let chat = wa.canon(client, &update.source.chat).await;
    let sender = wa.canon(client, &update.source.sender).await;
    let name = wa.store.known_name(&sender).unwrap_or_default();
    let what = match update.state {
        ChatActivity::Typing => "typing",
        ChatActivity::RecordingAudio => "recording",
        _ => "",
    };
    let picture = media::cached_picture(&wa.pictures, &sender);
    if let Some(bus) = wa.bus() {
        let activity = Activity {
            person: sender.clone(),
            name,
            what: what.to_string(),
            picture,
            ..Activity::default()
        };
        bus.activity(&chat, activity).await;
    }
    let faceless = !media::picture_known(&wa.pictures, &sender);
    if faceless && !what.is_empty() && is_group(&chat) && wa.on_screen(&chat) {
        want_typing_picture(wa, &sender);
    }
}

fn want_typing_picture(wa: &Wa, person: &str) {
    let (Ok(wa), Ok(client), Ok(jid)) = (wa.arc(), wa.client().cloned(), person.parse::<Jid>())
    else {
        return;
    };
    if !wa.typing_pictures_asked.begin(person, Instant::now()) {
        return;
    }
    let person = person.to_string();
    tokio::spawn(async move {
        let came = media::picture(&wa, &client, &jid).await.is_some();
        wa.typing_pictures_asked
            .ended(&person, came, Instant::now());
    });
}

pub(super) async fn on_presence(wa: &Wa, client: &Client, update: &PresenceUpdate) {
    let chat = wa.canon(client, &update.from).await;
    let online = update.status == PresenceStatus::Available;
    let last_seen = update.last_seen.map_or(0, |at| at.timestamp());
    if let Some(bus) = wa.bus() {
        bus.presence(&chat, online, last_seen).await;
    }
}
