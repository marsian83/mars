use std::collections::HashSet;
use std::future;
use std::net::IpAddr;
use std::net::SocketAddr;
use std::pin::pin;
use std::time::Duration;
use std::time::SystemTime;

use mars_link_proto::Identity;
use mars_link_proto::Joining;
use mars_link_proto::Paired;
use mars_link_proto::PairingCode;
use mars_link_proto::RecordReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::time;

use super::DeviceView;
use super::Hub;
use super::HubEvent;
use crate::beacon_sockets::Heard;
use crate::carrier::Carrier;
use crate::connections::accepted;
use crate::networks::LocalNetwork;
use crate::pairing_beacons::DevicePairingBeacons;
use crate::pairing_window::PAIRING_OPEN_FOR;
use crate::ports::bind_in_link_ports;
use crate::records_io::HANDSHAKE_TIMEOUT;
use crate::records_io::read_record;
use crate::records_io::write_record;
use crate::store::Group;

#[derive(Debug, thiserror::Error)]
pub enum JoinFailed {
    #[error("none of the code's addresses answered")]
    Unreachable,
    #[error("the pairing was declined, timed out, or the code is no longer open")]
    Refused,
}

const STILL_WAIT_FOR: Duration = Duration::from_secs(20);
const LAPTOP_QUEUE: usize = 8;
const CARRIER_QUEUE: usize = 2;

pub(super) struct Listening {
    join: u64,
    beacons: DevicePairingBeacons,
    tcp_port: Option<u16>,
    laptops: mpsc::Sender<IpAddr>,
    carriers: mpsc::Sender<Carrier>,
}

struct DialedIn {
    listener: Option<TcpListener>,
    laptops: mpsc::Receiver<IpAddr>,
    carriers: mpsc::Receiver<Carrier>,
}

struct Reached {
    carrier: Carrier,
    address: Option<IpAddr>,
}

pub(crate) struct Joined {
    join: u64,
    outcome: Result<(Paired, Option<IpAddr>), JoinFailed>,
    group: Option<Group>,
    reply: oneshot::Sender<Result<DeviceView, JoinFailed>>,
}

struct Attempt {
    identity: Identity,
    code: PairingCode,
    name: String,
    description: Vec<u8>,
}

impl Hub {
    pub(super) fn join(
        &mut self,
        code: PairingCode,
        description: Vec<u8>,
        reply: oneshot::Sender<Result<DeviceView, JoinFailed>>,
    ) {
        self.refresh_networks();
        let mut code = code;
        code.addresses
            .sort_by_key(|address| !on_any(&self.networks, address.ip()));
        let group = code.group.take().map(Group::from);
        self.joins_started += 1;
        let join = self.joins_started;
        let dialed_in = self.listen_for_the_laptop(join, &code);
        let attempt = Attempt {
            identity: Identity::from_private(*self.identity.private_bytes()),
            code,
            name: self.name.clone(),
            description,
        };
        let events = self.events.clone();
        tokio::spawn(async move {
            let outcome = attempt.run(dialed_in).await;
            events
                .send(HubEvent::Joined(Joined {
                    join,
                    outcome,
                    group,
                    reply,
                }))
                .await
                .ok();
        });
    }

    fn listen_for_the_laptop(&mut self, join: u64, code: &PairingCode) -> DialedIn {
        let listener = bind_in_link_ports()
            .inspect_err(|error| log::warn!("the laptop can't dial in to pair: {error}"))
            .ok();
        let tcp_port = listener
            .as_ref()
            .and_then(|listener| listener.local_addr().ok())
            .map(|address| address.port());
        let (laptops, heard) = mpsc::channel(LAPTOP_QUEUE);
        let (carriers, handed) = mpsc::channel(CARRIER_QUEUE);
        self.joining = Some(Listening {
            join,
            beacons: DevicePairingBeacons::new(&code.secret),
            tcp_port,
            laptops,
            carriers,
        });
        self.refresh_beacon_ports();
        DialedIn {
            listener,
            laptops: heard,
            carriers: handed,
        }
    }

    pub(super) fn offer_join_carrier(&self, carrier: Carrier) -> bool {
        self.joining
            .as_ref()
            .is_some_and(|listening| listening.carriers.try_send(carrier).is_ok())
    }

    pub(super) fn join_reaching(&self) -> bool {
        self.joining
            .as_ref()
            .is_some_and(|listening| !listening.carriers.is_closed())
    }

    pub(super) fn joining_beacon_port(&self) -> Option<u16> {
        self.joining
            .as_ref()
            .map(|listening| listening.beacons.port())
    }

    pub(super) fn heard_pairing_beacon(
        &mut self,
        bytes: &[u8],
        from: SocketAddr,
        heard: Heard,
    ) -> bool {
        let Some(listening) = &mut self.joining else {
            return false;
        };
        let now = SystemTime::now();
        let mine: Vec<IpAddr> = self
            .networks
            .iter()
            .map(|network| IpAddr::V4(network.address))
            .collect();
        if !listening.beacons.hear_announce(bytes, &mine, now) {
            return false;
        }
        let Some(tcp_port) = listening.tcp_port else {
            return true;
        };
        if listening.laptops.try_send(from.ip()).is_err() {
            return true;
        }
        log::debug!("the laptop reached in from {from} while pairing: answering back");
        let answer = listening.beacons.answer(now, tcp_port);
        self.beacon_sockets.reply(heard, &answer, from);
        true
    }

    pub(super) fn on_joined(&mut self, joined: Joined) {
        if self
            .joining
            .as_ref()
            .is_some_and(|listening| listening.join == joined.join)
        {
            self.joining = None;
            self.refresh_beacon_ports();
        }
        let answer = joined.outcome.map(|(paired, address)| {
            self.add_pair(paired, address, joined.group);
            let pair = self
                .pairs
                .last()
                .expect("add_pair pushes the new pair last");
            self.view(pair)
        });
        joined.reply.send(answer).ok();
    }
}

impl Attempt {
    async fn run(self, dialed_in: DialedIn) -> Result<(Paired, Option<IpAddr>), JoinFailed> {
        let Reached { carrier, address } =
            self.reach(dialed_in).await.ok_or(JoinFailed::Unreachable)?;
        self.exchange(carrier)
            .await
            .map(|paired| (paired, address))
            .ok_or(JoinFailed::Refused)
    }

    async fn reach(&self, dialed_in: DialedIn) -> Option<Reached> {
        let mut direct = pin!(self.dial_the_codes_addresses());
        let mut waiting = pin!(dialed_in.wait());
        tokio::select! {
            reached = &mut direct => if reached.is_some() {
                return reached;
            },
            reached = &mut waiting => return reached,
        }
        time::timeout(STILL_WAIT_FOR, waiting).await.ok().flatten()
    }

    async fn dial_the_codes_addresses(&self) -> Option<Reached> {
        for &address in &self.code.addresses {
            match time::timeout(HANDSHAKE_TIMEOUT, TcpStream::connect(address)).await {
                Ok(Ok(stream)) => return Some(Reached::by_network(stream, address)),
                _ => log::debug!("pairing address {address} did not answer"),
            }
        }
        None
    }

    async fn exchange(&self, mut carrier: Carrier) -> Option<Paired> {
        let (joining, hello) =
            Joining::start_described(&self.identity, &self.code, &self.name, &self.description);
        write_record(&mut carrier, &hello).await.ok()?;
        let mut records = RecordReader::default();
        let reply = time::timeout(PAIRING_OPEN_FOR, read_record(&mut carrier, &mut records))
            .await
            .ok()?
            .ok()?;
        joining.finish(&reply).ok()
    }
}

impl Reached {
    fn by_network(stream: TcpStream, address: SocketAddr) -> Self {
        Self {
            carrier: Box::new(stream),
            address: Some(address.ip()),
        }
    }
}

impl DialedIn {
    async fn wait(mut self) -> Option<Reached> {
        let mut laptops = HashSet::new();
        let mut hearing = true;
        let mut handed = true;
        loop {
            tokio::select! {
                biased;
                laptop = self.laptops.recv(), if hearing => match laptop {
                    Some(laptop) => {
                        laptops.insert(laptop);
                    }
                    None => hearing = false,
                },
                carrier = self.carriers.recv(), if handed => match carrier {
                    Some(carrier) => {
                        log::info!("reached the laptop over Bluetooth to pair");
                        return Some(Reached { carrier, address: None });
                    }
                    None => handed = false,
                },
                (stream, from) = accept(self.listener.as_ref()) => {
                    if laptops.contains(&from.ip()) {
                        log::info!("the laptop dialed in from {from} to pair");
                        return Some(Reached::by_network(stream, from));
                    }
                }
            }
        }
    }
}

async fn accept(listener: Option<&TcpListener>) -> (TcpStream, SocketAddr) {
    match listener {
        Some(listener) => accepted(|| listener.accept()).await,
        None => future::pending().await,
    }
}

fn on_any(networks: &[LocalNetwork], address: IpAddr) -> bool {
    let IpAddr::V4(address) = address else {
        return false;
    };
    networks.iter().any(|network| network.contains(address))
}
