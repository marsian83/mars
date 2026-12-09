use crate::clock::unix_now;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use log::{info, warn};
use whatsapp_rust::types::call::{CallAction, IncomingCall};
use whatsapp_rust::types::events::Event;
use whatsapp_rust::{Client, Jid};

use super::finish::{End, close_note, finish};
use super::state::{ANSWER, DECLINE, Live, changed};
use crate::audio;
use crate::bus::Call;
use crate::clock::whole_secs;
use crate::lock::lock;
use crate::notify::{self, Notification};
use crate::whatsapp::{APP, Wa, media};

const STALE_AFTER: Duration = Duration::from_secs(45);
const RING_FOR: Duration = Duration::from_mins(1);

struct Offer<'a> {
    call: &'a IncomingCall,
    id: &'a str,
    video: bool,
    group: bool,
    group_jid: Option<&'a Jid>,
}

fn do_not_disturb() -> bool {
    let Ok(root) = crate::state_root() else {
        return false;
    };
    std::fs::read_to_string(root.join("notifications.json"))
        .is_ok_and(|text| text.contains("\"dnd\": true"))
}

fn action_name(action: &CallAction) -> String {
    format!("{action:?}")
        .split([' ', '{', '('])
        .next()
        .unwrap_or("")
        .to_string()
}

pub(in crate::whatsapp) async fn on_event(wa: &Arc<Wa>, client: &Arc<Client>, event: &Event) {
    match event {
        Event::IncomingCall(call) => on_action(wa, client, call).await,
        Event::MissedCall(missed) => {
            if wa.calls.is(&missed.call_id) {
                finish(wa, &missed.call_id, End::Missed).await;
            }
        }
        Event::CallEndedElsewhere(elsewhere) => ended_elsewhere(wa, &elsewhere.call_id).await,
        _ => {}
    }
}

async fn on_action(wa: &Arc<Wa>, client: &Arc<Client>, call: &IncomingCall) {
    match &call.action {
        action
            if !matches!(
                action,
                CallAction::Offer { .. } | CallAction::Terminate { .. } | CallAction::Reject { .. }
            ) && log::log_enabled!(log::Level::Debug) =>
        {
            log::debug!(
                "call {}: {} from {}",
                action.call_id(),
                action_name(action),
                call.from
            );
        }
        CallAction::Offer {
            call_id,
            is_video,
            group_jid,
            ..
        } => {
            let offer = Offer {
                call,
                id: call_id,
                video: *is_video,
                group: group_jid.is_some() || call.group.is_some(),
                group_jid: group_jid.as_ref(),
            };
            on_offer(wa, client, &offer).await;
        }
        CallAction::Terminate {
            call_id, reason, ..
        } => on_terminate(wa, call, call_id, reason.as_deref()).await,
        CallAction::Reject {
            call_id, reason, ..
        } => on_reject(wa, call, call_id, reason.as_deref()).await,
        _ => {}
    }
}

async fn on_terminate(wa: &Arc<Wa>, call: &IncomingCall, call_id: &str, reason: Option<&str>) {
    info!("call {call_id}: ended ({})", reason.unwrap_or("no reason"));
    log::debug!("call {call_id}: ended by {}", call.from);
    let unanswered = lock(&wa.calls.live)
        .as_ref()
        .is_some_and(|live| live.handle.is_none());
    if wa.calls.is(call_id) && unanswered {
        finish(wa, call_id, End::Missed).await;
    }
}

async fn on_reject(wa: &Arc<Wa>, call: &IncomingCall, call_id: &str, reason: Option<&str>) {
    if let Some(why) = reason {
        info!("call {call_id}: one of their devices can't take it ({why})");
        log::debug!("call {call_id}: rejected by {}", call.from);
    } else if wa.calls.is(call_id) {
        if let Some(handle) = wa.calls.handle() {
            handle.hangup_local().await;
        }
        finish(wa, call_id, End::Declined).await;
    }
}

async fn ended_elsewhere(wa: &Arc<Wa>, call_id: &str) {
    let ours = {
        let mut slot = lock(&wa.calls.live);
        if slot
            .as_ref()
            .is_some_and(|live| live.info.id == call_id && live.handle.is_none())
        {
            slot.take()
        } else {
            None
        }
    };
    if let Some(live) = ours {
        drop(live.ring);
        close_note(live.note).await;
        changed(wa).await;
    }
}

fn is_old(call: &IncomingCall) -> bool {
    call.offline
        || call
            .timestamp
            .is_some_and(|at| unix_now() - at.timestamp() > whole_secs(STALE_AFTER))
}

fn shown_as(wa: &Wa, offer: &Offer<'_>, chat: String, name: String) -> (String, String, String) {
    let kind = if offer.video { "video" } else { "voice" };
    match offer.group_jid {
        Some(group_jid) => {
            let group_chat = group_jid.to_non_ad_string();
            let group_name = wa
                .store
                .group_name(&group_chat)
                .unwrap_or_else(|| "a group".to_string());
            (
                group_chat,
                group_name,
                format!("{name} · group {kind} call"),
            )
        }
        None if offer.group => (chat, name.clone(), format!("Group {kind} call with {name}")),
        None => (chat, name, format!("Incoming {kind} call")),
    }
}

async fn on_offer(wa: &Arc<Wa>, client: &Arc<Client>, offer: &Offer<'_>) {
    let call = offer.call;
    let chat = wa.canon(client, &call.from).await;
    let name = wa
        .store
        .name_of(&chat, call.notify.as_deref().unwrap_or(""), false);
    if is_old(call) {
        return;
    }
    let (chat, name, body) = shown_as(wa, offer, chat, name);
    if lock(&wa.calls.live).is_some() {
        client.voip().reject(call).await.ok();
        return;
    }
    let jid: Option<Jid> = chat.parse().ok();
    let picture = match &jid {
        Some(jid) => media::picture(wa, client, jid).await,
        None => None,
    };
    let muted = wa.store.muted(&chat) || do_not_disturb();
    let ring = if muted {
        None
    } else {
        audio::ring().map_err(|e| warn!("can't ring: {e}")).ok()
    };
    let info = Call {
        id: offer.id.to_string(),
        chat,
        name: name.clone(),
        picture: picture
            .as_deref()
            .and_then(|path| path.to_str())
            .unwrap_or("")
            .to_string(),
        state: "ringing".to_string(),
        incoming: true,
        video: offer.video,
        muted: false,
        since: unix_now(),
        group: offer.group,
        ..Call::default()
    };
    *lock(&wa.calls.live) = Some(Live::new(info, Some(call.clone()), None, ring, None));
    changed(wa).await;
    info!("call {}: ringing", offer.id);
    ring_notification(wa, &name, &body, picture.as_deref()).await;
    stop_ringing_after(wa, offer.id);
}

async fn ring_notification(wa: &Wa, name: &str, body: &str, picture: Option<&Path>) {
    let note = notify::send(Notification {
        app: APP,
        icon: "call-start",
        title: name,
        body,
        image: picture,
        actions: &[(ANSWER, "Answer"), (DECLINE, "Decline")],
        critical: true,
        category: "call.incoming",
        ..Default::default()
    })
    .await;
    if let (Ok(note), Some(live)) = (note, lock(&wa.calls.live).as_mut()) {
        live.note = note;
    }
}

fn stop_ringing_after(wa: &Arc<Wa>, id: &str) {
    let (wa, id) = (Arc::clone(wa), id.to_string());
    tokio::spawn(async move {
        tokio::time::sleep(RING_FOR).await;
        let ringing = lock(&wa.calls.live)
            .as_ref()
            .is_some_and(|live| live.info.id == id && live.handle.is_none());
        if ringing {
            finish(&wa, &id, End::Missed).await;
        }
    });
}
