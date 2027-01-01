use std::net::IpAddr;
use std::net::SocketAddr;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use mars_link_proto::Dialing;
use mars_link_proto::KnownPeer;
use mars_link_proto::PublicKey;
use mars_link_proto::RecordReader;
use mars_link_proto::Session;
use mars_link_proto::answer;

use super::Hub;
use super::Notice;
use crate::carrier::Carrier;
use crate::carrier::LinkKind;
use crate::carrier::Route;
use crate::carrier::Via;
use crate::connections::Dial;
use crate::connections::DialPath;
use crate::connections::Dialed;
use crate::connections::Initiation;
use crate::connections::LinkFailed;
use crate::connections::LinkReply;
use crate::connections::spawn_dial;
use crate::lane::Lane;
use crate::lane::LaneKind;
use crate::link_task::Link;
use crate::link_task::LinkId;
use crate::link_task::LinkStart;
use crate::link_task::Side;
use crate::networks::LocalNetwork;

const REKEY_RETRY: Duration = Duration::from_mins(1);

struct NewLink {
    peer: PublicKey,
    side: Side,
    route: Route,
    carrier: Carrier,
    records: RecordReader,
    session: Session,
    first_record: Option<Vec<u8>>,
}

impl Hub {
    pub(super) fn dial(&mut self, peer: PublicKey, address: SocketAddr) {
        if !self.dialing.contains(&peer) && self.start_dial(peer, DialPath::Tcp(address), None) {
            self.dialing.insert(peer);
        }
    }

    pub(super) fn open_carried(
        &mut self,
        peer: PublicKey,
        carrier: Carrier,
        route: Route,
        reply: LinkReply,
    ) {
        if self.pair(peer).is_none() {
            reply.send(Err(LinkFailed::NotPaired)).ok();
            return;
        }
        if route == Route::Bluetooth && self.linked_otherwise(peer) {
            reply.send(Err(LinkFailed::AlreadyLinked)).ok();
            return;
        }
        self.start_dial(peer, DialPath::Carried(carrier, route), Some(reply));
    }

    fn start_dial(&self, peer: PublicKey, path: DialPath, reply: Option<LinkReply>) -> bool {
        let Some(pair) = self.pair(peer) else {
            return false;
        };
        let (dialing, initiation) =
            Dialing::start(&self.identity, &peer, &pair.secret, SystemTime::now());
        let dial = Dial {
            peer,
            path,
            dialing,
            initiation,
            reply,
        };
        spawn_dial(dial, self.events.clone());
        true
    }

    pub(super) fn on_initiation(&mut self, initiation: Initiation) {
        let Initiation {
            carrier,
            records,
            route,
            message,
            reply,
        } = initiation;
        let known: Vec<KnownPeer<'_>> = self
            .pairs
            .iter()
            .map(|pair| KnownPeer {
                key: pair.key,
                secret: &pair.secret,
                last_accepted: pair.last_accepted,
            })
            .collect();
        #[cfg(test)]
        if self.rig.deaf {
            return;
        }
        let answered = match answer(&self.identity, &known, &message) {
            Ok(answered) => answered,
            Err(error) => {
                log::debug!("refused a link over {route}: {error}");
                if let Some(reply) = reply {
                    reply.send(Err(LinkFailed::Refused)).ok();
                }
                return;
            }
        };
        let address = self.address_to_remember(route);
        if let Some(pair) = self.pairs.iter_mut().find(|pair| pair.key == answered.peer) {
            pair.last_accepted = Some(answered.sent_at);
            pair.last_address = address.or(pair.last_address);
        }
        self.save_pairs();
        self.install_link(NewLink {
            peer: answered.peer,
            side: Side::Answerer,
            route,
            carrier,
            records,
            session: answered.session,
            first_record: Some(answered.reply),
        });
        if let Some(reply) = reply {
            reply.send(Ok(answered.peer)).ok();
        }
    }

    pub(super) fn on_dialed(&mut self, dialed: Dialed) {
        let Dialed {
            peer,
            route,
            carrier,
            records,
            session,
            reply,
        } = dialed;
        if route.via() == Via::Network {
            self.dialing.remove(&peer);
        }
        if route == Route::Bluetooth && self.linked_otherwise(peer) {
            if let Some(reply) = reply {
                reply.send(Err(LinkFailed::AlreadyLinked)).ok();
            }
            return;
        }
        let address = self.address_to_remember(route);
        let Some(pair) = self.pairs.iter_mut().find(|pair| pair.key == peer) else {
            if let Some(reply) = reply {
                reply.send(Err(LinkFailed::NotPaired)).ok();
            }
            return;
        };
        if route.via() == Via::Network {
            pair.last_address = address.or(pair.last_address);
            self.save_pairs();
        }
        self.install_link(NewLink {
            peer,
            side: Side::Dialer,
            route,
            carrier,
            records,
            session,
            first_record: None,
        });
        if let Some(reply) = reply {
            reply.send(Ok(peer)).ok();
        }
    }

    pub(super) fn address_to_remember(&self, route: Route) -> Option<IpAddr> {
        let Route::Network { peer, local } = route else {
            return None;
        };
        let through_direct_group =
            matches!(local, IpAddr::V4(local) if self.is_direct_group_address(local));
        (!through_direct_group).then_some(peer.ip())
    }

    fn install_link(&mut self, link: NewLink) {
        let via = link.route.via();
        self.next_link_id += 1;
        log::info!(
            "linked to {} over {} as {:?}",
            link.peer,
            link.route,
            link.side
        );
        let start = LinkStart {
            id: LinkId(self.next_link_id),
            peer: link.peer,
            side: link.side,
            route: link.route,
            carrier: link.carrier,
            records: link.records,
            session: link.session,
            first_record: link.first_record,
        };
        let before = self.link_kind(link.peer);
        let spawned = Link::spawn(start, self.events.clone(), self.notices.room());
        self.tell_direct_group(&spawned);
        self.tell_networks(&spawned);
        let mut replaced = self.links.insert((link.peer, via), spawned).is_some();
        if via == Via::Bluetooth
            && link.side == Side::Answerer
            && self.links.remove(&(link.peer, Via::Network)).is_some()
        {
            log::info!(
                "{} opened a Bluetooth link: its network link was gone",
                link.peer
            );
            replaced = true;
        }
        if via == Via::Bluetooth && !self.has_network_link(link.peer) {
            self.announcing.restart();
        }
        if via != Via::Bluetooth && self.links.remove(&(link.peer, Via::Bluetooth)).is_some() {
            log::info!(
                "the Bluetooth link to {} gave way to {}",
                link.peer,
                link.route
            );
            replaced = true;
        }
        if replaced {
            self.notify(Notice::LinkReplaced(link.peer));
        }
        if self.link_kind(link.peer) != before {
            self.notify(Notice::DevicesChanged);
        }
    }

    pub(super) fn on_link_closed(&mut self, peer: PublicKey, via: Via, id: LinkId) {
        if !self
            .links
            .get(&(peer, via))
            .is_some_and(|link| link.id == id)
        {
            return;
        }
        self.links.remove(&(peer, via));
        if via == Via::Network || self.linked_via(peer).is_none() {
            self.announcing.restart();
        }
        if self.linked_via(peer).is_some() {
            self.notify(Notice::LinkReplaced(peer));
        }
        self.notify(Notice::DevicesChanged);
    }

    fn linked_otherwise(&self, peer: PublicKey) -> bool {
        self.linked_via(peer)
            .is_some_and(|via| via != Via::Bluetooth)
    }

    pub(super) fn linked_via(&self, peer: PublicKey) -> Option<Via> {
        [Via::Cable, Via::Network, Via::Bluetooth]
            .into_iter()
            .find(|&via| self.links.contains_key(&(peer, via)))
    }

    pub(super) fn link_kind(&self, peer: PublicKey) -> Option<LinkKind> {
        let via = self.linked_via(peer)?;
        match via {
            Via::Cable => return Some(LinkKind::Cable),
            Via::Bluetooth => return Some(LinkKind::Bluetooth),
            Via::Network => {}
        }
        let link = self.links.get(&(peer, via))?;
        let through_group =
            link.interface.is_some() && link.interface == self.direct_group_interface;
        Some(if through_group {
            LinkKind::WifiDirect
        } else {
            LinkKind::Wifi
        })
    }

    pub(super) fn set_direct_group_interface(&mut self, interface: Option<String>) {
        if self.direct_group_interface == interface {
            return;
        }
        self.direct_group_interface = interface;
        let changed = self.links.keys().any(|&(_, via)| via == Via::Network);
        if changed {
            self.notify(Notice::DevicesChanged);
        }
    }

    pub(super) fn has_network_link(&self, peer: PublicKey) -> bool {
        self.links.contains_key(&(peer, Via::Network))
    }

    pub(super) fn end_links_through(&mut self, gone: &[LocalNetwork]) {
        let before = self.links.len();
        self.links.retain(|&(peer, _), link| {
            let through_gone = runs_through(link.route, gone);
            if through_gone {
                log::info!(
                    "link to {peer} over {} ended: its network is gone",
                    link.route
                );
            }
            !through_gone
        });
        if self.links.len() == before {
            return;
        }
        self.announcing.restart();
        self.notify(Notice::DevicesChanged);
    }

    pub(super) fn unlink(&mut self, peer: PublicKey) {
        self.links.retain(|&(key, _), _| key != peer);
    }

    pub(super) fn next_rekey_at(&self) -> Option<Instant> {
        self.links
            .values()
            .filter(|link| link.side == Side::Dialer && link.route.via() == Via::Network)
            .map(|link| link.rekey_at)
            .min()
    }

    pub(super) fn rekey_due_links(&mut self, now: Instant) {
        let due: Vec<(PublicKey, SocketAddr)> = self
            .links
            .iter_mut()
            .filter_map(|(&(peer, _), link)| match link.route {
                Route::Network { peer: address, .. }
                    if link.side == Side::Dialer && link.rekey_at <= now =>
                {
                    link.rekey_at = now + REKEY_RETRY;
                    Some((peer, address))
                }
                _ => None,
            })
            .collect();
        for (peer, address) in due {
            self.dial(peer, address);
        }
    }

    pub(super) fn send(&self, key: PublicKey, message: Vec<u8>) -> bool {
        self.linked_via(key)
            .and_then(|via| self.links.get(&(key, via)))
            .is_some_and(|link| link.send_if_open(message))
    }

    pub(super) fn lane(&self, key: PublicKey, kind: LaneKind) -> Option<Lane> {
        self.linked_via(key)
            .filter(|&via| via != Via::Bluetooth || kind != LaneKind::Live)
            .and_then(|via| self.links.get(&(key, via)))
            .map(|link| link.lane(kind))
    }
}

fn runs_through(route: Route, networks: &[LocalNetwork]) -> bool {
    match route {
        Route::Network {
            peer: SocketAddr::V4(peer),
            ..
        } => networks.iter().any(|network| network.contains(*peer.ip())),
        Route::Network {
            peer: SocketAddr::V6(_),
            ..
        }
        | Route::Cable
        | Route::Bluetooth => false,
    }
}
