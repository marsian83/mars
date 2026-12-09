use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use log::{info, warn};
use whatsapp_rust::voip::{CallEvent, CallEvents, CallHandle};
use whatsapp_rust::wacore::voip_control::CallPhase;

use super::finish::{End, finish};
use super::group::{fetch_faces, log_roster, others_in, update_people};
use super::pictures::on_their_video;
use super::state::changed;
use super::tell::tell_ours;
use crate::whatsapp::Wa;

const TICK_EVERY: Duration = Duration::from_millis(400);
const GROUP_STATS_EVERY_TICKS: u32 = 12;

#[derive(Default)]
struct Watched {
    begun: bool,
    relay_up: bool,
    ticks: u32,
}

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
    if state == "active"
        && let Err(e) = tell_ours(wa).await
    {
        warn!("telling them of our video: {e}");
    }
    changed(wa).await;
}

pub(super) fn watch(wa: Arc<Wa>, handle: CallHandle) {
    tokio::spawn(async move {
        let id = handle.call_id().to_string();
        follow(&wa, &handle, &id).await;
        handle.hangup_local().await;
        finish(&wa, &id, End::Over).await;
    });
}

async fn follow(wa: &Arc<Wa>, handle: &CallHandle, id: &str) {
    let mut events = handle.take_events();
    let mut tick = tokio::time::interval(TICK_EVERY);
    let mut watched = Watched::default();
    loop {
        tokio::select! {
            () = handle.wait_ended() => {
                on_ended(id, handle, events.as_mut()).await;
                break;
            }
            event = next_event(events.as_mut()) => match event {
                Some(event) => {
                    if watched.on_event(wa, handle, id, event).await.is_break() {
                        break;
                    }
                }
                None => events = None,
            },
            _ = tick.tick() => {
                if watched.on_tick(wa, handle, id).await.is_break() {
                    break;
                }
            }
        }
    }
}

async fn next_event(events: Option<&mut CallEvents>) -> Option<CallEvent> {
    match events {
        Some(events) => events.recv().await.ok(),
        None => std::future::pending().await,
    }
}

async fn on_ended(id: &str, handle: &CallHandle, mut events: Option<&mut CallEvents>) {
    info!("call {id}: media at the end {:?}", handle.media_stats());
    let mut last = Vec::new();
    let mut relay_refused = false;
    while let Some(event) = events.as_mut().and_then(|e| e.try_recv().ok()) {
        relay_refused |= matches!(event, CallEvent::RelayAllocateFailed(_));
        last.push(format!("{event:?}"));
    }
    if relay_refused {
        give_up(id, handle).await;
    }
    info!(
        "call {id}: ended ({:?}) {}",
        handle.phase(),
        last.join("; ")
    );
}

async fn give_up(id: &str, handle: &CallHandle) {
    let ended = handle.terminate().await;
    info!("call {id}: ended over there too ({ended:?})");
}

impl Watched {
    async fn on_event(
        &mut self,
        wa: &Arc<Wa>,
        handle: &CallHandle,
        id: &str,
        event: CallEvent,
    ) -> ControlFlow<()> {
        match event {
            CallEvent::MediaConnected => moved_to(wa, handle, "active").await,
            CallEvent::Closed(why) => {
                info!("call {id}: media closed ({why:?})");
                return ControlFlow::Break(());
            }
            CallEvent::MediaSetupFailed(why) => warn!("call {id}: {why}"),
            CallEvent::PeerVideoStateChanged {
                state,
                upgrade_token,
                ..
            } => on_their_video(wa, handle, state, upgrade_token).await,
            CallEvent::RelayAllocateFailed(code) => {
                warn!("call {id}: the relay refused us ({code})");
                give_up(id, handle).await;
            }
            CallEvent::RelayAllocated => self.on_relay_allocated(wa, handle, id).await,
            CallEvent::GroupUpdated(_) | CallEvent::HandRaised { .. } => {
                self.on_roster_changed(wa, handle, id).await;
            }
            event @ CallEvent::RtcpReceived { .. } => log::debug!("call {id}: {event:?}"),
            CallEvent::Reaction {
                participant,
                emoji: Some(emoji),
                removed: false,
                ..
            } => {
                let who = wa.store.name_of(&participant.to_non_ad_string(), "", true);
                if let Some(bus) = wa.bus() {
                    bus.call_reaction(&who, &emoji).await;
                }
            }
            other => log::debug!("call {id}: {other:?}"),
        }
        ControlFlow::Continue(())
    }

    async fn on_relay_allocated(&mut self, wa: &Arc<Wa>, handle: &CallHandle, id: &str) {
        info!("call {id}: relay allocated");
        self.relay_up = true;
        if others_in(wa, handle) {
            moved_to(wa, handle, "active").await;
        }
    }

    async fn on_roster_changed(&self, wa: &Arc<Wa>, handle: &CallHandle, id: &str) {
        log_roster(id, handle);
        if update_people(wa, handle) {
            changed(wa).await;
            fetch_faces(wa, handle);
        }
        if handle.phase() == Some(CallPhase::Active) || (self.relay_up && others_in(wa, handle)) {
            moved_to(wa, handle, "active").await;
        }
    }

    async fn on_tick(&mut self, wa: &Arc<Wa>, handle: &CallHandle, id: &str) -> ControlFlow<()> {
        let phase = handle.phase();
        self.begun |= phase.is_some();
        let group = handle.group_state().is_some();
        self.ticks += 1;
        if group && self.ticks.is_multiple_of(GROUP_STATS_EVERY_TICKS) {
            log::debug!("call {id}: media {:?}", handle.media_stats());
        }
        let state = match phase {
            Some(CallPhase::Connecting)
                if group
                    && others_in(wa, handle)
                    && (self.relay_up || handle.media_stats().rtp_received > 0) =>
            {
                "active"
            }
            Some(CallPhase::Connecting) => "connecting",
            Some(CallPhase::Active)
                if handle.media_connected() || handle.group_state().is_some() =>
            {
                "active"
            }
            Some(CallPhase::Ended) => {
                info!("call {id}: phase ended");
                return ControlFlow::Break(());
            }
            None if self.begun => {
                info!("call {id}: phase gone");
                return ControlFlow::Break(());
            }
            _ => return ControlFlow::Continue(()),
        };
        moved_to(wa, handle, state).await;
        ControlFlow::Continue(())
    }
}
