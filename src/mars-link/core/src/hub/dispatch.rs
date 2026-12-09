use std::time::Duration;
use std::time::Instant;

use tokio::sync::mpsc;
use tokio::time;

use super::Command;
use super::Hub;
use super::HubEvent;
use super::discovery;
use crate::carrier::Via;

const IDLE_WAKE: Duration = Duration::from_hours(1);

impl Hub {
    pub(crate) async fn run(mut self, mut events: mpsc::Receiver<HubEvent>) {
        self.refresh_beacon_ports();
        self.refresh_networks();
        loop {
            let wake = self.next_wake();
            tokio::select! {
                event = events.recv() => {
                    let Some(event) = event else { return };
                    self.handle(event);
                }
                () = time::sleep_until(wake.into()) => self.on_wake(),
            }
        }
    }

    pub(super) fn handle(&mut self, event: HubEvent) {
        match event {
            HubEvent::NetworksChanged { place } => {
                if place != self.given_place {
                    self.given_place = place;
                    self.announcing.restart();
                }
                self.refresh_networks();
                self.refresh_pairing_code();
            }
            HubEvent::LookNow => {
                log::info!("looking now");
                self.refresh_networks();
                self.announcing.restart();
            }
            HubEvent::Datagram { bytes, from, heard } => self.on_datagram(&bytes, from, heard),
            HubEvent::Initiation(initiation) => self.on_initiation(initiation),
            HubEvent::BluetoothOpened(opened) => self.on_bluetooth_opened(opened),
            HubEvent::Dialed(dialed) => self.on_dialed(dialed),
            HubEvent::DialFailed { peer, via } => {
                if via == Via::Network {
                    self.dialing.remove(&peer);
                }
            }
            HubEvent::Message {
                peer,
                message,
                room,
            } => self.on_message(peer, message, room),
            HubEvent::LinkClosed { peer, via, id } => self.on_link_closed(peer, via, id),
            HubEvent::JoinRequested(attempt) => self.on_join_requested(*attempt),
            HubEvent::JoinWithdrawn { from } => self.on_join_withdrawn(from),
            HubEvent::PairingExpired { window } => self.on_pairing_expired(window),
            HubEvent::Joined(joined) => self.on_joined(joined),
            HubEvent::Command(command) => self.on_command(command),
        }
    }

    pub(super) fn on_command(&mut self, command: Command) {
        match command {
            Command::Devices(reply) => {
                reply.send(self.device_views()).ok();
            }
            Command::StartPairing(reply) => {
                reply.send(self.start_pairing()).ok();
            }
            Command::AnswerPairing { accept, reply } => {
                reply.send(self.answer_pairing(accept)).ok();
            }
            Command::CancelPairing(reply) => {
                self.end_pairing();
                reply.send(()).ok();
            }
            Command::PairingClosesAt(reply) => {
                let closes_at = self.pairing.as_ref().map(|window| window.closes_at);
                reply.send(closes_at).ok();
            }
            Command::Join {
                code,
                description,
                reply,
            } => self.join(code, description, reply),
            Command::Forget { key, reply } => {
                reply.send(self.forget(key)).ok();
            }
            Command::Send {
                key,
                message,
                reply,
            } => {
                reply.send(self.send(key, message)).ok();
            }
            Command::Lane { key, kind, reply } => {
                reply.send(self.lane(key, kind)).ok();
            }
            Command::OpenCarried {
                peer,
                carrier,
                route,
                reply,
            } => self.open_carried(peer, carrier, route, reply),
            Command::OfferJoinCarrier { carrier, reply } => {
                reply.send(self.offer_join_carrier(carrier)).ok();
            }
            Command::JoinReaching(reply) => {
                reply.send(self.join_reaching()).ok();
            }
            Command::SetDirectGroupInterface(interface) => {
                self.set_direct_group_interface(interface);
            }
        }
    }

    pub(super) fn next_wake(&self) -> Instant {
        let now = Instant::now();
        [
            self.announcing.next_at(),
            self.next_rekey_at(),
            Some(discovery::next_utc_midnight(now)),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(now + IDLE_WAKE)
    }

    pub(super) fn on_wake(&mut self) {
        let now = Instant::now();
        self.refresh_beacon_ports();
        if self.announcing.next_at().is_some_and(|at| at <= now) {
            self.announce();
        }
        self.rekey_due_links(now);
    }
}
