//! Calls, one at a time: ringing, answering, placing, hanging up, the camera on and off.
//! The call itself (signalling, the relay, the codecs) is the library's; this holds where
//! the one call stands, feeds it the microphone, the speakers and the camera (video.rs),
//! and tells the shell.
//!
//! A group call is placed and answered here too; the library never calls one connected (that's
//! a two-person call's word), so it's on once its relay is ours and someone else is in it
//! (watch()). A video call is
//! answered with the camera on, as on a phone; a voice call becomes one when either side
//! turns a camera on (theirs is taken with ours still off).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::call::{CallAction, IncomingCall};
use whatsapp_rust::voip::{CallEvent, CallHandle, VideoState};
use whatsapp_rust::wacore::voip_control::CallPhase;

use super::video::{self, Video};
use super::{APP, Wa, media, now_secs};
use crate::audio::{self, Ring};
use crate::bus::Call;
use crate::notify::{self, Notification};
use crate::screen::Screen;
use crate::store::{Message, status};

const ANSWER: &str = "answer";
const DECLINE: &str = "decline";
/// An offer older than this when it reaches us has rung out on the phone already.
const STALE: Duration = Duration::from_secs(45);
/// Nobody rings longer than this; the caller's own hang-up normally comes well before.
const RING_FOR: Duration = Duration::from_secs(60);

struct Live {
    info: Call,
    /// The offer, while it's still ours to answer.
    offer: Option<IncomingCall>,
    handle: Option<CallHandle>,
    ring: Option<Ring>,
    note: u32,
    /// When sound first went both ways (s); 0 before.
    connected: i64,
    /// The echo canceller in front of the microphone and speakers while the call lasts.
    echo: Option<crate::audio::EchoCancel>,
    /// Its video, once there is any either way (or our camera is asked for).
    video: Option<Arc<Video>>,
    /// The camera was on when a screen began to be shared (it comes back when sharing stops).
    camera_before_share: bool,
    /// A picture of theirs has come (see `their_picture`).
    pictured: bool,
}

#[derive(Default)]
pub struct Calls {
    live: Mutex<Option<Live>>,
    /// One telling of our video at a time (see `tell_ours`).
    telling: tokio::sync::Mutex<()>,
}

/// How a call came to its end, for the line it leaves in the chat.
enum End {
    Missed,
    Declined,
    Over,
}

impl Calls {
    pub fn info(&self) -> Call {
        self.live
            .lock()
            .unwrap()
            .as_ref()
            .map(|live| live.info.clone())
            .unwrap_or_default()
    }

    fn is(&self, id: &str) -> bool {
        self.live
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|live| live.info.id == id)
    }

    fn set_state(&self, id: &str, state: &str) -> bool {
        let mut live = self.live.lock().unwrap();
        match live.as_mut() {
            Some(live) if live.info.id == id && live.info.state != state => {
                live.info.state = state.to_string();
                // picked up (a group call connects before anyone's in it: it rings on till then)
                if state == "active" || (state == "connecting" && !live.info.group) {
                    live.ring = None;
                }
                if state == "active" && live.connected == 0 {
                    live.connected = now_secs();
                    live.info.since = live.connected;
                }
                true
            }
            _ => false,
        }
    }

    /// The notification's button, if `note` is the call's.
    pub fn button(&self, note: u32, key: &str) -> Option<&'static str> {
        let live = self.live.lock().unwrap();
        let live = live
            .as_ref()
            .filter(|live| live.note == note && note != 0)?;
        match key {
            ANSWER | "default" if live.info.state == "ringing" => Some(ANSWER),
            DECLINE => Some(DECLINE),
            _ => None,
        }
    }
}

async fn changed(wa: &Wa) {
    if let Some(bus) = wa.bus() {
        bus.call_changed().await;
    }
}

/// Do Not Disturb is the shell's (its notifications' state file): no ringing then.
fn do_not_disturb() -> bool {
    let Ok(root) = crate::state_root() else {
        return false;
    };
    std::fs::read_to_string(root.join("notifications.json"))
        .is_ok_and(|text| text.contains("\"dnd\": true"))
}

fn length(seconds: i64) -> String {
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

fn action_name(action: &CallAction) -> String {
    format!("{action:?}")
        .split([' ', '{', '('])
        .next()
        .unwrap_or("")
        .to_string()
}

/// The call is over, however it ended: forget it, and leave a line in its chat.
async fn finish(wa: &Wa, id: &str, end: End) {
    let Some(live) = ({
        let mut slot = wa.calls.live.lock().unwrap();
        if slot.as_ref().is_some_and(|live| live.info.id == id) {
            slot.take()
        } else {
            None
        }
    }) else {
        return;
    };
    if let Some(pictures) = live.video.as_ref() {
        pictures.close();
    }
    drop(live.ring);
    if live.note != 0 {
        notify::close(live.note).await;
    }
    let kind = if live.info.video { "video" } else { "voice" };
    let incoming = live.info.incoming;
    let text = match end {
        End::Missed if incoming => format!("Missed {kind} call"),
        End::Missed => "No answer".to_string(),
        End::Declined if incoming => format!("Declined {kind} call"),
        End::Declined => "Call declined".to_string(),
        End::Over if live.connected > 0 => {
            format!(
                "{} call · {}",
                if live.info.video { "Video" } else { "Voice" },
                length(now_secs() - live.connected)
            )
        }
        End::Over if incoming => format!("Missed {kind} call"),
        End::Over => "No answer".to_string(),
    };
    let missed = incoming && live.connected == 0 && !matches!(end, End::Declined);
    let chat = live.info.chat.as_str();
    let message_id = format!("call-{id}");
    let message = Message {
        chat,
        id: &message_id,
        sender: if incoming { chat } else { "" },
        sender_name: "",
        from_me: !incoming,
        ts: now_secs(),
        kind: "call",
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: None,
    };
    // A missed call waits for you like a message; any other is only history.
    if wa
        .store
        .add_message(&message, false, missed)
        .unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &message_id))
    {
        bus.message(chat, shown).await;
    }
    if missed && !wa.store.muted(chat) {
        let picture = media::cached_picture(&wa.pictures, chat);
        let picture = (!picture.is_empty()).then(|| std::path::PathBuf::from(picture));
        wa.notes
            .show(chat, &live.info.name, text, picture.as_deref())
            .await;
    }
    info!("call {id} over");
    changed(wa).await;
}

/// The call is at `state` now. Once it's on, a mute chosen while it rang is told to them
/// (the library keeps that one to this side: no device had the call yet), and so is what
/// there is of our video.
async fn moved_to(wa: &Arc<Wa>, handle: &CallHandle, state: &str) {
    if !wa.calls.set_state(handle.call_id(), state) {
        return;
    }
    if state == "active"
        && wa.calls.info().muted
        && let Err(e) = handle.set_muted(true).await
    {
        warn!("telling them we're muted: {e}");
    }
    // (a video call that came on with our camera switched off: they see it off)
    if state == "active"
        && let Err(e) = tell_ours(wa).await
    {
        warn!("telling them of our video: {e}");
    }
    changed(wa).await;
}

/// Follows a call that has a handle until it ends.
fn watch(wa: Arc<Wa>, handle: CallHandle) {
    tokio::spawn(async move {
        let id = handle.call_id().to_string();
        let mut events = handle.take_events();
        let mut tick = tokio::time::interval(Duration::from_millis(400));
        // A call just placed may not have a phase yet: "none" only means over once it had one.
        let mut begun = false;
        // A group call is never "Active" in the library (nor MediaConnected: those are a
        // two-person call's): it's on once its relay is ours and someone else is in it.
        let mut relay_up = false;
        let mut ticks = 0u32;
        loop {
            tokio::select! {
                () = handle.wait_ended() => {
                    info!("call {id}: media at the end {:?}", handle.media_stats());
                    // (why is in what the call said last, if it said)
                    let mut last = Vec::new();
                    let mut relay_refused = false;
                    while let Some(event) = events.as_mut().and_then(|e| e.try_recv().ok()) {
                        relay_refused |= matches!(event, CallEvent::RelayAllocateFailed(_));
                        last.push(format!("{event:?}"));
                    }
                    if relay_refused {
                        give_up(&id, &handle).await;
                    }
                    info!("call {id}: ended ({:?}) {}", handle.phase(), last.join("; "));
                    break;
                }
                event = async {
                    match events.as_mut() {
                        Some(events) => events.recv().await.ok(),
                        None => std::future::pending().await,
                    }
                } => match event {
                    Some(CallEvent::MediaConnected) => moved_to(&wa, &handle, "active").await,
                    Some(CallEvent::Closed(why)) => {
                        info!("call {id}: media closed ({why:?})");
                        break;
                    }
                    Some(CallEvent::MediaSetupFailed(why)) => warn!("call {id}: {why}"),
                    Some(CallEvent::PeerVideoStateChanged { state, upgrade_token, .. }) => {
                        on_their_video(&wa, &handle, state, upgrade_token).await;
                    }
                    // the relay turned us away: the library ends it here, but not over there
                    Some(CallEvent::RelayAllocateFailed(code)) => {
                        warn!("call {id}: the relay refused us ({code})");
                        give_up(&id, &handle).await;
                    }
                    Some(CallEvent::RelayAllocated) => {
                        info!("call {id}: relay allocated");
                        relay_up = true;
                        if others_in(&wa, &handle) {
                            moved_to(&wa, &handle, "active").await;
                        }
                    }
                    // a group call: who's in it, whose hand is up; it's on once the relay is
                    Some(CallEvent::GroupUpdated(_) | CallEvent::HandRaised { .. }) => {
                        log_roster(&id, &handle);
                        if people(&wa, &handle) {
                            changed(&wa).await;
                            fetch_faces(&wa, &handle);
                        }
                        if handle.phase() == Some(CallPhase::Active) || (relay_up && others_in(&wa, &handle)) {
                            moved_to(&wa, &handle, "active").await;
                        }
                    }
                    // what the other side says it gets of ours: the proof our media reaches them
                    Some(event @ CallEvent::RtcpReceived { .. }) => log::debug!("call {id}: {event:?}"),
                    Some(CallEvent::Reaction { participant, emoji: Some(emoji), removed: false, .. }) => {
                        let who = wa.store.name_of(&participant.to_non_ad_string(), "", true);
                        if let Some(bus) = wa.bus() {
                            bus.call_reaction(&who, &emoji).await;
                        }
                    }
                    Some(other) => log::debug!("call {id}: {other:?}"),
                    None => events = None,
                },
                _ = tick.tick() => {
                    let phase = handle.phase();
                    begun |= phase.is_some();
                    let group = handle.group_state().is_some();
                    ticks += 1;
                    if group && ticks.is_multiple_of(12) {  // (every ~5 s)
                        log::debug!("call {id}: media {:?}", handle.media_stats());
                    }
                    let state = match phase {
                        Some(CallPhase::Connecting)
                            if group && others_in(&wa, &handle) && (relay_up || handle.media_stats().rtp_received > 0) =>
                        {
                            "active"
                        }
                        Some(CallPhase::Connecting) => "connecting",
                        Some(CallPhase::Active) if handle.media_connected() || handle.group_state().is_some() => "active",
                        Some(CallPhase::Ended) => {
                            info!("call {id}: phase ended");
                            break;
                        }
                        None if begun => {
                            info!("call {id}: phase gone");
                            break;
                        }
                        _ => continue,
                    };
                    moved_to(&wa, &handle, state).await;
                }
            }
        }
        handle.hangup_local().await;
        finish(&wa, &id, End::Over).await;
    });
}

pub async fn on_event(wa: &Arc<Wa>, client: &Arc<Client>, event: &Event) {
    match event {
        Event::IncomingCall(call) => match &call.action {
            action
                if !matches!(
                    action,
                    CallAction::Offer { .. }
                        | CallAction::Terminate { .. }
                        | CallAction::Reject { .. }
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
                let group = group_jid.is_some() || call.group.is_some();
                on_offer(
                    wa,
                    client,
                    call,
                    call_id,
                    *is_video,
                    group,
                    group_jid.as_ref(),
                )
                .await;
            }
            // Before it was answered this is the caller giving up; after, the end of the call.
            CallAction::Terminate {
                call_id, reason, ..
            } => {
                info!(
                    "call {call_id}: ended ({})",
                    reason.as_deref().unwrap_or("no reason")
                );
                log::debug!("call {call_id}: ended by {}", call.from);
                let unanswered = wa
                    .calls
                    .live
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|live| live.handle.is_none());
                if wa.calls.is(call_id) && unanswered {
                    finish(wa, call_id, End::Missed).await;
                }
            }
            // A reason ("busy", "enc") is one of their devices that can't take it (a linked one
            // without calls, one already in a call): their others ring on. None is a decline.
            CallAction::Reject {
                call_id, reason, ..
            } => {
                if let Some(why) = reason {
                    info!("call {call_id}: one of their devices can't take it ({why})");
                    log::debug!("call {call_id}: rejected by {}", call.from);
                } else if wa.calls.is(call_id) {
                    let handle = wa
                        .calls
                        .live
                        .lock()
                        .unwrap()
                        .as_ref()
                        .and_then(|live| live.handle.clone());
                    if let Some(handle) = handle {
                        handle.hangup_local().await;
                    }
                    finish(wa, call_id, End::Declined).await;
                }
            }
            _ => {}
        },
        Event::MissedCall(missed) => {
            if wa.calls.is(&missed.call_id) {
                finish(wa, &missed.call_id, End::Missed).await;
            }
        }
        // Answered or declined on the phone: nothing left to do here, and nothing was missed.
        Event::CallEndedElsewhere(elsewhere) => {
            let ours = {
                let mut slot = wa.calls.live.lock().unwrap();
                if slot
                    .as_ref()
                    .is_some_and(|live| live.info.id == elsewhere.call_id && live.handle.is_none())
                {
                    slot.take()
                } else {
                    None
                }
            };
            if let Some(live) = ours {
                drop(live.ring);
                if live.note != 0 {
                    notify::close(live.note).await;
                }
                changed(wa).await;
            }
        }
        _ => {}
    }
}

async fn on_offer(
    wa: &Arc<Wa>,
    client: &Arc<Client>,
    call: &IncomingCall,
    id: &str,
    video: bool,
    group: bool,
    group_jid: Option<&Jid>,
) {
    let chat = wa.canon(client, &call.from).await;
    let name = wa
        .store
        .name_of(&chat, call.notify.as_deref().unwrap_or(""), false);
    let kind = if video { "video" } else { "voice" };
    let old = call.offline
        || call
            .timestamp
            .is_some_and(|at| now_secs() - at.timestamp() > STALE.as_secs() as i64);
    if old {
        return; // it rang on the phone while we were away; the phone has its missed call
    }
    // a group's call: shown as the group's, with who's calling
    let (chat, name, body) = match group_jid {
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
        None if group => (chat, name.clone(), format!("Group {kind} call with {name}")),
        None => (chat, name, format!("Incoming {kind} call")),
    };
    if wa.calls.live.lock().unwrap().is_some() {
        // Already on a call: the second caller gets "busy", as on the phone.
        let _ = client.voip().reject(call).await;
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
        id: id.to_string(),
        chat: chat.clone(),
        name: name.clone(),
        picture: picture
            .as_deref()
            .and_then(|path| path.to_str())
            .unwrap_or("")
            .to_string(),
        state: "ringing".to_string(),
        incoming: true,
        video,
        muted: false,
        since: now_secs(),
        group,
        ..Call::default()
    };
    *wa.calls.live.lock().unwrap() = Some(Live {
        info,
        offer: Some(call.clone()),
        handle: None,
        ring,
        note: 0,
        connected: 0,
        echo: None,
        video: None,
        camera_before_share: false,
        pictured: false,
    });
    changed(wa).await;
    info!("call {id}: ringing");
    let note = notify::send(Notification {
        app: APP,
        icon: "call-start",
        title: &name,
        body: &body,
        image: picture.as_deref(),
        actions: &[(ANSWER, "Answer"), (DECLINE, "Decline")],
        critical: true,
        category: "call.incoming",
        ..Default::default()
    })
    .await;
    if let (Ok(note), Some(live)) = (note, wa.calls.live.lock().unwrap().as_mut()) {
        live.note = note;
    }
    // Should the caller's hang-up never reach us, it still stops ringing.
    let (wa, id) = (wa.clone(), id.to_string());
    tokio::spawn(async move {
        tokio::time::sleep(RING_FOR).await;
        let ringing = wa
            .calls
            .live
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|live| live.info.id == id && live.handle.is_none());
        if ringing {
            finish(&wa, &id, End::Missed).await;
        }
    });
}

pub async fn answer(wa: &Arc<Wa>) -> Result<()> {
    let offer = {
        let mut slot = wa.calls.live.lock().unwrap();
        let live = slot.as_mut().ok_or_else(|| anyhow!("no call is ringing"))?;
        live.ring = None;
        live.offer
            .take()
            .ok_or_else(|| anyhow!("that call is answered already"))?
    };
    let id = offer.action.call_id().to_string();
    let client = wa.client()?;
    let echo = audio::EchoCancel::start(&wa.account.id);
    let wanted_video = wa
        .calls
        .live
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|live| live.info.video);
    let pictures = wanted_video.then(|| new_video(wa));
    let started = async {
        let (mic, speaker) = (
            audio::microphone(echo.as_ref().map(|echo| echo.microphone.as_str()))?,
            audio::speaker(echo.as_ref().map(|echo| echo.speaker.as_str()))?,
        );
        let voip = client.voip();
        // (Opus for one person: MLOW's decoder drops a phone's 10 ms frames as each sentence
        // starts, losing its first words; a group answers per member, so it keeps MLOW)
        let accept = if offer.group.is_some() {
            voip.accept(&offer).audio(mic, speaker)
        } else {
            voip.accept(&offer).audio_opus(mic, speaker)
        };
        let accept = match &pictures {
            // a video call is answered with the camera on, as a phone does
            Some(pictures) => {
                pictures.camera_on();
                accept.video(
                    video::Source(pictures.clone()),
                    video::Sink(pictures.clone()),
                )
            }
            None => accept,
        };
        accept.start().await.map_err(|e| anyhow!("{e}"))
    };
    let handle = match started.await {
        Ok(handle) => handle,
        Err(e) => {
            if let Some(pictures) = &pictures {
                pictures.close(); // (the camera was on for it)
            }
            // Couldn't take it (no microphone, say): the caller hears a decline, not endless ringing.
            let _ = client.voip().reject(&offer).await;
            finish(wa, &id, End::Missed).await;
            return Err(e);
        }
    };
    let note = {
        let mut slot = wa.calls.live.lock().unwrap();
        match slot.as_mut().filter(|live| live.info.id == id) {
            Some(live) => {
                live.handle = Some(handle.clone());
                live.echo = echo;
                if let Some(pictures) = pictures.clone() {
                    live.set_video(pictures);
                }
                live.info.state = "connecting".to_string();
                std::mem::take(&mut live.note)
            }
            None => {
                // (they hung up while it was being answered)
                if let Some(pictures) = &pictures {
                    pictures.close();
                }
                0
            }
        }
    };
    if note != 0 {
        notify::close(note).await;
    }
    changed(wa).await;
    their_picture(wa).await;
    watch(wa.clone(), handle);
    Ok(())
}

pub async fn start(wa: &Arc<Wa>, chat: &str, with_video: bool) -> Result<()> {
    let group = super::is_group(chat);
    let client = wa.client()?;
    let peer: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    if wa.calls.live.lock().unwrap().is_some() {
        bail!("already on a call");
    }
    let name = if group {
        wa.store
            .group_name(chat)
            .unwrap_or_else(|| "Group call".to_string())
    } else {
        wa.store.name_of(chat, "", false)
    };
    let echo = audio::EchoCancel::start(&wa.account.id);
    let (mic, speaker) = (
        audio::microphone(echo.as_ref().map(|echo| echo.microphone.as_str()))?,
        audio::speaker(echo.as_ref().map(|echo| echo.speaker.as_str()))?,
    );
    let pictures = with_video.then(|| new_video(wa));
    let voip = client.voip();
    let placed = if group {
        // the whole group rings (as the group's own call button does)
        let placed = voip.group_call_by_id(&peer).audio(mic, speaker);
        match &pictures {
            Some(pictures) => {
                pictures.camera_on();
                placed
                    .video(
                        video::Source(pictures.clone()),
                        video::Sink(pictures.clone()),
                    )
                    .start()
                    .await
            }
            None => placed.start().await,
        }
    } else {
        // (Opus, as when answering: MLOW's decoder drops a phone's 10 ms frames)
        let placed = voip.call(&peer).audio_opus(mic, speaker);
        match &pictures {
            Some(pictures) => {
                pictures.camera_on();
                placed
                    .video(
                        video::Source(pictures.clone()),
                        video::Sink(pictures.clone()),
                    )
                    .start()
                    .await
            }
            None => placed.start().await,
        }
    };
    let handle = match placed {
        Ok(handle) => handle,
        Err(e) => {
            if let Some(pictures) = &pictures {
                pictures.close();
            }
            bail!("{e}");
        }
    };
    let info = Call {
        id: handle.call_id().to_string(),
        chat: chat.to_string(),
        name,
        picture: media::cached_picture(&wa.pictures, chat),
        state: "calling".to_string(),
        incoming: false,
        video: with_video,
        muted: false,
        since: now_secs(),
        group,
        ..Call::default()
    };
    info!("call {}: calling", info.id);
    let ring = audio::ringback(echo.as_ref().map(|echo| echo.speaker.as_str()))
        .map_err(|e| warn!("can't play the ringback: {e}"))
        .ok();
    *wa.calls.live.lock().unwrap() = Some(Live {
        info,
        offer: None,
        handle: Some(handle.clone()),
        ring,
        note: 0,
        connected: 0,
        echo,
        video: None,
        camera_before_share: false,
        pictured: false,
    });
    if let Some(pictures) = pictures
        && let Some(live) = wa.calls.live.lock().unwrap().as_mut()
    {
        live.set_video(pictures);
    }
    changed(wa).await;
    watch(wa.clone(), handle);
    Ok(())
}

/// Ends the call, whatever state it's in: declines one that's ringing, hangs up any other.
pub async fn hang_up(wa: &Arc<Wa>) -> Result<()> {
    let (id, offer, handle) = {
        let mut slot = wa.calls.live.lock().unwrap();
        let live = slot.as_mut().ok_or_else(|| anyhow!("no call"))?;
        live.ring = None;
        (live.info.id.clone(), live.offer.take(), live.handle.clone())
    };
    if let Some(handle) = handle {
        info!("call {id}: hanging up ({:?})", handle.terminate().await);
        finish(wa, &id, End::Over).await;
    } else if let Some(offer) = offer {
        if let Ok(client) = wa.client() {
            let _ = client.voip().reject(&offer).await;
        }
        finish(wa, &id, End::Declined).await;
    }
    Ok(())
}

pub async fn mute(wa: &Arc<Wa>, muted: bool) -> Result<()> {
    let handle = wa
        .calls
        .live
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|live| live.handle.clone());
    let handle = handle.ok_or_else(|| anyhow!("no call"))?;
    handle.set_muted(muted).await.map_err(|e| anyhow!("{e}"))?;
    if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
        live.info.muted = muted;
    }
    changed(wa).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths() {
        assert_eq!(length(7), "7 s");
        assert_eq!(length(120), "2 min");
        assert_eq!(length(125), "2 min 5 s");
    }

    #[test]
    fn what_the_call_is_told_of_our_video() {
        use VideoState::*;
        // a voice call whose camera couldn't come on (switched off with the key) the first
        // time it was asked for: once it does, the call becomes a video call, not a resume
        assert_eq!(to_tell(Disabled, Disabled, true, false), Tell::Start);
        assert_eq!(to_tell(Disabled, Disabled, false, true), Tell::Nothing);
        // their camera on, ours never was: ours opened beside it
        assert_eq!(to_tell(Disabled, Enabled, true, false), Tell::Resume);
        // stopped (the camera off, or switched off with the key), back
        assert_eq!(to_tell(Stopped, Enabled, true, false), Tell::Resume);
        assert_eq!(to_tell(Stopped, Stopped, true, false), Tell::Resume);
        // a video call placed or answered with the camera switched off: they see it off
        assert_eq!(to_tell(Enabled, Enabled, false, true), Tell::Stop);
        // a camera still starting, or a pipeline being started again: nothing yet
        assert_eq!(to_tell(Enabled, Enabled, false, false), Tell::Nothing);
        assert_eq!(to_tell(Enabled, Enabled, true, false), Tell::Nothing);
        assert_eq!(to_tell(Stopped, Enabled, false, true), Tell::Nothing);
        // an asking under way, either way
        assert_eq!(
            to_tell(UpgradeRequestV2, Disabled, true, false),
            Tell::Nothing
        );
        assert_eq!(
            to_tell(Disabled, UpgradeRequestV2, true, false),
            Tell::Nothing
        );
    }
}

impl Live {
    /// The call has video (or our camera is asked for): where the shell finds it, and whether
    /// our camera is on.
    fn set_video(&mut self, pictures: Arc<Video>) {
        let (theirs, ours) = pictures.pipe_paths();
        self.info.camera = pictures.camera();
        self.info.sharing = pictures.sharing();
        self.info.video_in = theirs.to_string_lossy().into_owned();
        self.info.video_out = ours.to_string_lossy().into_owned();
        self.video = Some(pictures);
    }
}

/// A call's video, its "the shell began to show theirs" asking them for a picture to start on.
fn new_video(wa: &Arc<Wa>) -> Arc<Video> {
    let (weak, theirs, noted, grouped) = (
        Arc::downgrade(wa),
        Arc::downgrade(wa),
        Arc::downgrade(wa),
        Arc::downgrade(wa),
    );
    let flowed = Arc::downgrade(wa);
    Video::new(
        wa.account.runtime_dir(),
        Box::new(move || {
            let Some(wa) = weak.upgrade() else { return };
            let handle = wa
                .calls
                .live
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|live| live.handle.clone());
            if let Some(handle) = handle {
                handle.request_peer_keyframe(whatsapp_rust::voip::KeyframeUrgency::Immediate);
            }
        }),
        Box::new(move |quarters| {
            let Some(wa) = theirs.upgrade() else { return };
            if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
                live.info.turned = quarters;
                live.pictured = true;
            }
            tokio::spawn(async move {
                their_picture(&wa).await;
                changed(&wa).await;
            });
        }),
        // (from a task: it may be told while the call's lock is held, a video being dropped)
        Arc::new(move |note: &'static str| {
            let (Some(wa), Ok(runtime)) = (noted.upgrade(), tokio::runtime::Handle::try_current())
            else {
                return;
            };
            runtime.spawn(async move {
                if note == "share-ended" {
                    // (the shared window closed, or the desktop stopped it: as if Stop Sharing)
                    if let Err(e) = share_screen(&wa, false).await {
                        warn!("after the shared screen went: {e}");
                    }
                    return;
                }
                let news = match wa.calls.live.lock().unwrap().as_mut() {
                    Some(live) if live.info.camera_note != note => {
                        live.info.camera_note = note.to_string();
                        true
                    }
                    _ => false,
                };
                if news {
                    changed(&wa).await;
                }
            });
        }),
        Arc::new(move || {
            let (Some(wa), Ok(runtime)) = (flowed.upgrade(), tokio::runtime::Handle::try_current())
            else {
                return;
            };
            runtime.spawn(async move {
                if let Err(e) = tell_ours(&wa).await {
                    warn!("telling them of our video: {e}");
                }
            });
        }),
        Box::new(move |pictures| {
            let Some(wa) = grouped.upgrade() else { return };
            if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
                live.info.pictures = pictures;
            }
            tokio::spawn(async move { changed(&wa).await });
        }),
    )
}

/// A call that began as a video call has their camera on with no word of it, so their
/// picture coming is the word: shown once it has come and the call (which may get its
/// handle after the picture) holds their camera to be on.
async fn their_picture(wa: &Arc<Wa>) {
    let handle = match wa.calls.live.lock().unwrap().as_ref() {
        Some(live) if live.pictured => live.handle.clone(),
        _ => None,
    };
    if handle
        .and_then(|handle| handle.video_states())
        .is_some_and(|(_, theirs)| theirs == VideoState::Enabled)
    {
        set_their_video(wa, true).await;
    }
}

/// Their camera came on (or asks to: taken, with ours still off), or went off.
async fn on_their_video(
    wa: &Arc<Wa>,
    handle: &CallHandle,
    state: VideoState,
    token: Option<whatsapp_rust::voip::VideoUpgradeToken>,
) {
    let id = handle.call_id().to_string();
    info!("call {id}: their video {state:?}");
    match state {
        VideoState::UpgradeRequest | VideoState::UpgradeRequestV2 => {
            let Some(token) = token else { return };
            let Some(pictures) = existing_or_new_video(wa) else {
                return;
            };
            // (our direction is on, with nothing in it until the camera is)
            if let Err(e) = handle
                .accept_video(
                    token,
                    video::Source(pictures.clone()),
                    video::Sink(pictures),
                )
                .await
            {
                warn!("call {id}: taking their video: {e}");
            }
            set_their_video(wa, true).await;
        }
        // (UpgradeAccept: they take ours, which says nothing of theirs)
        VideoState::Enabled => {
            if existing_or_new_video(wa).is_some() {
                set_their_video(wa, true).await;
            }
        }
        state if state.is_inactive_for_call_mode() || state == VideoState::Paused => {
            set_their_video(wa, false).await
        }
        _ => {}
    }
}

/// The call's video, made now if it has none; None once there's no call to hold it.
fn existing_or_new_video(wa: &Arc<Wa>) -> Option<Arc<Video>> {
    let mut slot = wa.calls.live.lock().unwrap();
    let live = slot.as_mut()?;
    if let Some(pictures) = live.video.clone() {
        return Some(pictures);
    }
    let pictures = new_video(wa);
    live.set_video(pictures.clone());
    Some(pictures)
}

async fn set_their_video(wa: &Arc<Wa>, on: bool) {
    let moved = match wa.calls.live.lock().unwrap().as_mut() {
        Some(live) if live.info.their_video != on => {
            live.info.their_video = on;
            live.info.video |= on;
            true
        }
        _ => false,
    };
    if moved {
        changed(wa).await;
    }
}

/// Our camera on or off; on in a voice call makes it a video call. Off tells the other
/// side (their phone shows our camera off, not a frozen picture); on again takes it back up.
/// On while a screen is shared: the camera takes the screen's place.
pub async fn camera(wa: &Arc<Wa>, on: bool) -> Result<()> {
    picture(wa, if on { Picture::Camera } else { Picture::Off }).await
}

/// A screen (or a window) shared, in the camera's place: chosen in the desktop's picker
/// (put away: nothing changes). Stopped: the camera comes back if it was on before, else
/// our video goes off.
pub async fn share_screen(wa: &Arc<Wa>, on: bool) -> Result<()> {
    {
        let live = wa.calls.live.lock().unwrap();
        let live = live.as_ref().ok_or_else(|| anyhow!("no call"))?;
        live.handle
            .as_ref()
            .ok_or_else(|| anyhow!("the call isn't on yet"))?;
    }
    if on {
        let Some(screen) = Screen::pick().await? else {
            info!("no screen chosen to share");
            return Ok(());
        };
        info!("sharing a screen (PipeWire node {})", screen.node);
        let camera_was = wa
            .calls
            .live
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|l| l.video.clone())
            .is_some_and(|v| v.camera());
        picture(wa, Picture::Screen(screen)).await?;
        if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
            live.camera_before_share = camera_was;
        }
        return Ok(());
    }
    let (sharing, back) = match wa.calls.live.lock().unwrap().as_ref() {
        Some(live) => (
            live.video.as_ref().is_some_and(|v| v.sharing()),
            live.camera_before_share,
        ),
        None => return Ok(()),
    };
    if !sharing {
        return Ok(());
    }
    if back && picture(wa, Picture::Camera).await.is_ok() {
        return Ok(());
    }
    picture(wa, Picture::Off).await
}

/// What our video shows.
enum Picture {
    Camera,
    Screen(Screen),
    Off,
}

async fn picture(wa: &Arc<Wa>, want: Picture) -> Result<()> {
    {
        let live = wa.calls.live.lock().unwrap();
        let live = live.as_ref().ok_or_else(|| anyhow!("no call"))?;
        live.handle
            .as_ref()
            .ok_or_else(|| anyhow!("the call isn't on yet"))?;
    }
    match want {
        Picture::Off => {
            let had = wa
                .calls
                .live
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|live| live.video.clone());
            if let Some(pictures) = had {
                pictures.camera_off();
            }
        }
        Picture::Screen(screen) => {
            let pictures = existing_or_new_video(wa).ok_or_else(|| anyhow!("the call is over"))?;
            if !pictures.share(screen) {
                bail!("the screen can't be shared");
            }
        }
        // (switched off with the camera key, it comes on with the key: the call is told then)
        Picture::Camera => existing_or_new_video(wa)
            .ok_or_else(|| anyhow!("the call is over"))?
            .camera_on(),
    }
    let told = tell_ours(wa).await;
    if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
        live.info.camera = live.video.as_ref().is_some_and(|v| v.camera());
        live.info.sharing = live.video.as_ref().is_some_and(|v| v.sharing());
    }
    changed(wa).await;
    told
}

/// What the call is to be told of our video, from what it holds of it now (ours, theirs)
/// and what there is of our picture.
#[derive(Debug, PartialEq, Eq)]
enum Tell {
    Nothing,
    /// A voice call becomes a video call (they're asked).
    Start,
    /// Our direction, stopped, taken back up (or first opened, theirs being on).
    Resume,
    /// Our direction stopped: their phone shows our camera off, not a picture standing still.
    Stop,
}

/// `flowing`: our picture is flowing. `none_wanted`: no picture is to be sent (the camera
/// off, or switched off with the camera key); a camera still starting is neither.
fn to_tell(ours: VideoState, theirs: VideoState, flowing: bool, none_wanted: bool) -> Tell {
    let sending = !ours.is_inactive_for_call_mode();
    if flowing && !sending {
        if theirs.is_upgrade_request() {
            Tell::Nothing // (their asking is answered by taking it: on_their_video)
        } else if ours == VideoState::Stopped || !theirs.is_inactive_for_call_mode() {
            Tell::Resume
        } else {
            Tell::Start
        }
    } else if !flowing && none_wanted && ours == VideoState::Enabled {
        Tell::Stop
    } else {
        Tell::Nothing
    }
}

/// The call told what there is of our video, once it's on: our picture flowing is sent
/// (a voice call made a video call, a stopped direction taken back up), none is stopped.
/// What the call holds is asked of the library, so a camera that couldn't come on before
/// leaves nothing wrong behind. Our picture can't be sent: the camera goes off.
async fn tell_ours(wa: &Arc<Wa>) -> Result<()> {
    let _one = wa.calls.telling.lock().await;
    let (handle, pictures) = {
        let live = wa.calls.live.lock().unwrap();
        match live.as_ref() {
            Some(Live {
                handle: Some(handle),
                video: Some(pictures),
                info,
                ..
            }) if info.state == "active" => (handle.clone(), pictures.clone()),
            _ => return Ok(()),
        }
    };
    let Some((ours, theirs)) = handle.video_states() else {
        return Ok(());
    };
    let flowing = pictures.flowing();
    let none_wanted = pictures.blocked() || (!pictures.camera() && !pictures.sharing());
    let tell = to_tell(ours, theirs, flowing, none_wanted);
    if tell == Tell::Nothing {
        return Ok(());
    }
    let id = handle.call_id().to_string();
    info!("call {id}: our video: {tell:?} (ours {ours:?}, theirs {theirs:?})");
    let (source, sink) = (
        video::Source(pictures.clone()),
        video::Sink(pictures.clone()),
    );
    let told = match tell {
        Tell::Start => handle.start_video(source, sink).await,
        Tell::Resume => handle.resume_video(source, sink).await,
        Tell::Stop => handle.stop_video().await,
        Tell::Nothing => Ok(()),
    };
    match told {
        Ok(()) => {
            if tell != Tell::Stop
                && let Some(live) = wa.calls.live.lock().unwrap().as_mut()
            {
                live.info.video = true;
            }
            Ok(())
        }
        Err(e) if tell == Tell::Stop => bail!("telling them our camera went off: {e}"),
        Err(e) => {
            pictures.camera_off();
            if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
                live.info.camera = false;
                live.info.sharing = false;
            }
            changed(wa).await;
            bail!("{e}")
        }
    }
}

/// A call that can't go on (the relay refused us): the other side told it's over too, or
/// their phone rings on until it gives up (the library stops only its own end).
async fn give_up(id: &str, handle: &CallHandle) {
    let ended = handle.terminate().await;
    info!("call {id}: ended over there too ({ended:?})");
}

/// Our own ids (lid and phone number), as a group call's roster names its people.
fn me(wa: &Wa) -> Vec<String> {
    wa.client()
        .ok()
        .map(|client| {
            [client.lid(), client.pn()]
                .into_iter()
                .flatten()
                .map(|jid| jid.to_non_ad_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Someone besides us is in the group call (connected, not just rung).
fn others_in(wa: &Wa, handle: &CallHandle) -> bool {
    let me = me(wa);
    let Some(state) = handle.group_state() else {
        return false;
    };
    state.snapshot().is_some_and(|snapshot| {
        snapshot
            .participants
            .iter()
            .any(|p| p.is_connected() && !me.contains(&p.jid.to_non_ad_string()))
    })
}

/// A group call's roster as it stands, us included: who is in what state, on which devices.
fn log_roster(id: &str, handle: &CallHandle) {
    let Some(state) = handle.group_state() else {
        return;
    };
    let Some(snapshot) = state.snapshot() else {
        return;
    };
    let people: Vec<String> = snapshot
        .participants
        .iter()
        .map(|p| {
            format!(
                "{} {} {:?}",
                p.jid,
                p.state.as_deref().unwrap_or("?"),
                p.devices
            )
        })
        .collect();
    log::debug!("call {id}: roster {}", people.join(" | "));
}

/// A call's name from who is in it: "Alice & Bo", "Alice, Bo & Dev", "Alice, Bo & 2 others".
fn names_of(people: &[(String, String, String, bool, String)]) -> String {
    let names: Vec<&str> = people.iter().map(|person| person.1.as_str()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [first, second] => format!("{first} & {second}"),
        [first, second, third] => format!("{first}, {second} & {third}"),
        [first, second, rest @ ..] => format!("{first}, {second} & {} others", rest.len()),
    }
}

/// The pictures of the people in a group call that we don't hold yet, fetched; the call
/// told again once any has come.
fn fetch_faces(wa: &Arc<Wa>, handle: &CallHandle) {
    let faceless: Vec<Jid> = match wa.calls.live.lock().unwrap().as_ref() {
        Some(live) => live
            .info
            .people
            .iter()
            .filter(|p| p.4.is_empty())
            .filter_map(|p| p.0.parse().ok())
            .collect(),
        None => return,
    };
    let Ok(client) = wa.client().cloned() else {
        return;
    };
    let (wa, handle) = (wa.clone(), handle.clone());
    tokio::spawn(async move {
        let mut came = false;
        for jid in &faceless {
            came |= media::picture(&wa, &client, jid).await.is_some();
        }
        if came && people(&wa, &handle) {
            changed(&wa).await;
        }
    });
}

/// Who's in a group call now (you aside), and whose hand is up, from the library's roster.
/// A call that began between two is named after everyone in it from then on. True if it
/// changed.
fn people(wa: &Wa, handle: &CallHandle) -> bool {
    let Some(state) = handle.group_state() else {
        return false;
    };
    let me = me(wa);
    let raised: Vec<String> = state
        .raised_hands()
        .iter()
        .map(|jid| jid.to_non_ad_string())
        .collect();
    let mut people = Vec::new();
    let mut hand = false;
    if let Some(snapshot) = state.snapshot() {
        for person in &snapshot.participants {
            let id = person.jid.to_non_ad_string();
            let up = raised.contains(&id);
            if me.contains(&id) {
                hand = up;
                continue;
            }
            let name = wa.store.name_of(&id, "", true);
            let picture = media::cached_picture(&wa.pictures, &id);
            people.push((
                id,
                name,
                person.state.clone().unwrap_or_default(),
                up,
                picture,
            ));
        }
    }
    let mut slot = wa.calls.live.lock().unwrap();
    let Some(live) = slot.as_mut() else {
        return false;
    };
    let moved = live.info.people != people || live.info.hand != hand || !live.info.group;
    if !super::is_group(&live.info.chat) && !people.is_empty() {
        live.info.name = names_of(&people);
    }
    live.info.people = people;
    live.info.hand = hand;
    live.info.group = true;
    moved
}

fn on_handle(wa: &Wa) -> Result<CallHandle> {
    let live = wa.calls.live.lock().unwrap();
    let live = live.as_ref().ok_or_else(|| anyhow!("no call"))?;
    live.handle
        .clone()
        .ok_or_else(|| anyhow!("the call isn't on yet"))
}

/// Your hand up or down, for everyone in the group call to see.
pub async fn raise_hand(wa: &Arc<Wa>, raised: bool) -> Result<()> {
    let handle = on_handle(wa)?;
    handle
        .set_hand_raised(raised)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
        live.info.hand = raised;
    }
    changed(wa).await;
    Ok(())
}

/// An emoji, shown a moment to everyone in the group call.
pub async fn react(wa: &Arc<Wa>, emoji: &str) -> Result<()> {
    let handle = on_handle(wa)?;
    handle.send_reaction(emoji).map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

/// Someone into the call: invited if they aren't in it (a call between two becomes a group
/// call), rung again if they are and aren't on.
pub async fn add_person(wa: &Arc<Wa>, person: &str) -> Result<()> {
    let handle = on_handle(wa)?;
    let jid: Jid = person.parse().map_err(|e| anyhow!("{person}: {e}"))?;
    let listed = wa
        .calls
        .live
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|live| live.info.people.iter().any(|p| p.0 == person));
    let done = if listed {
        handle.ring_participant(&jid).await
    } else {
        handle.invite_participant(&jid).await
    };
    done.map_err(|e| anyhow!("{e}"))?;
    info!(
        "call {}: {} someone",
        handle.call_id(),
        if listed { "rang again" } else { "invited" }
    );
    log::debug!(
        "call {}: {} {person}",
        handle.call_id(),
        if listed { "rang again" } else { "invited" }
    );
    if let Some(live) = wa.calls.live.lock().unwrap().as_mut() {
        live.info.group = true;
    }
    people(wa, &handle);
    changed(wa).await;
    fetch_faces(wa, &handle);
    Ok(())
}
