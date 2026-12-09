use std::collections::HashMap;
use std::collections::HashSet;

use mars_link_proto::BeaconInbox;
use mars_link_proto::DirectGroup;
use mars_link_proto::Identity;
use mars_link_proto::PublicKey;
use tokio::sync::mpsc;

use super::DeviceView;
use super::HubEvent;
use super::Notice;
use super::discovery;
use super::joining;
use crate::beacon_sockets::BeaconSockets;
use crate::carrier::Via;
use crate::link_task::Link;
use crate::networks::LocalNetwork;
use crate::notices::NoticeSender;
use crate::pairing_window::PairingWindow;
use crate::store::Pair;
use crate::store::Store;
use crate::subnets::KnownSubnets;

pub(crate) struct HubParts {
    pub(crate) identity: Identity,
    pub(crate) name: String,
    pub(crate) store: Store,
    pub(crate) pairs: Vec<Pair>,
    pub(crate) link_port: u16,
    pub(crate) beacon_sockets: BeaconSockets,
    pub(crate) known_subnets: KnownSubnets,
    pub(crate) direct_group: Option<DirectGroup>,
    pub(crate) notices: NoticeSender,
    pub(crate) events: mpsc::Sender<HubEvent>,
}

pub(crate) struct Hub {
    pub(super) identity: Identity,
    pub(super) name: String,
    pub(super) store: Store,
    pub(super) pairs: Vec<Pair>,
    pub(super) links: HashMap<(PublicKey, Via), Link>,
    pub(super) dialing: HashSet<PublicKey>,
    pub(super) next_link_id: u64,
    pub(super) inbox: BeaconInbox,
    pub(super) beacon_sockets: BeaconSockets,
    pub(super) link_port: u16,
    pub(super) direct_group: Option<DirectGroup>,
    pub(super) direct_group_interface: Option<String>,
    pub(super) networks: Vec<LocalNetwork>,
    pub(super) given_place: Option<String>,
    pub(super) known_subnets: KnownSubnets,
    pub(super) announcing: discovery::Announcing,
    pub(super) pairing: Option<PairingWindow>,
    pub(super) joining: Option<joining::Listening>,
    pub(super) joins_started: u64,
    pub(super) windows_opened: u64,
    pub(super) notices: NoticeSender,
    pub(super) events: mpsc::Sender<HubEvent>,
    #[cfg(test)]
    pub(super) rig: Rig,
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct Rig {
    pub(crate) networks: Option<Vec<LocalNetwork>>,
    pub(crate) place: Option<String>,
    pub(crate) deaf: bool,
}

impl Hub {
    pub(crate) fn new(parts: HubParts) -> Self {
        Self {
            identity: parts.identity,
            name: parts.name,
            store: parts.store,
            pairs: parts.pairs,
            links: HashMap::new(),
            dialing: HashSet::new(),
            next_link_id: 0,
            inbox: BeaconInbox::default(),
            beacon_sockets: parts.beacon_sockets,
            link_port: parts.link_port,
            direct_group: parts.direct_group,
            direct_group_interface: None,
            networks: Vec::new(),
            given_place: None,
            known_subnets: parts.known_subnets,
            announcing: discovery::Announcing::default(),
            pairing: None,
            joining: None,
            joins_started: 0,
            windows_opened: 0,
            notices: parts.notices,
            events: parts.events,
            #[cfg(test)]
            rig: Rig::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn rig(&mut self, rig: Rig) {
        self.given_place.clone_from(&rig.place);
        self.rig = rig;
        self.announcing.restart();
    }

    pub(super) fn device_views(&self) -> Vec<DeviceView> {
        self.pairs.iter().map(|pair| self.view(pair)).collect()
    }

    pub(super) fn view(&self, pair: &Pair) -> DeviceView {
        DeviceView {
            key: pair.key.to_string(),
            name: pair.name.clone(),
            link: self.link_kind(pair.key),
            address: pair
                .last_address
                .map(|address| address.to_string())
                .unwrap_or_default(),
            presence: pair.key.presence_id().to_string(),
            direct_group: pair.direct_group.clone(),
        }
    }

    pub(super) fn pair(&self, key: PublicKey) -> Option<&Pair> {
        self.pairs.iter().find(|pair| pair.key == key)
    }

    pub(super) fn save_pairs(&self) {
        if let Err(error) = self.store.save_pairs(&self.pairs) {
            log::error!("couldn't save the paired devices: {error}");
        }
    }

    pub(super) fn notify(&self, notice: Notice) {
        self.notices.send(notice);
    }
}
