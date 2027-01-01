use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use mars_link_proto::Identity;
use mars_link_proto::JoinRequest;
use mars_link_proto::OneTimeSecret;
use mars_link_proto::RecordReader;
use tokio::io::AsyncReadExt;
use tokio::io::ReadHalf;
use tokio::io::WriteHalf;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time;

use crate::carrier::Carrier;
use crate::carrier::Route;
use crate::connections::accepted;
use crate::hub::HubEvent;
use crate::pairing_beacons::LaptopPairingBeacons;
use crate::records_io::HANDSHAKE_TIMEOUT;
use crate::records_io::read_record_in_time;

pub(crate) const PAIRING_OPEN_FOR: Duration = Duration::from_mins(5);
const DIALED_QUEUE: usize = 4;
const REDIAL_AFTER: Duration = Duration::from_secs(6);

pub(crate) struct JoinAttempt {
    pub(crate) request: JoinRequest,
    pub(crate) reply_to: WriteHalf<Carrier>,
    pub(crate) from: Route,
    pub(crate) _watching: WithdrawalWatch,
}

impl JoinAttempt {
    pub(crate) fn new(
        request: JoinRequest,
        carrier: Carrier,
        from: Route,
        events: &mpsc::Sender<HubEvent>,
    ) -> Self {
        let (heard_from, reply_to) = tokio::io::split(carrier);
        let watching = WithdrawalWatch(tokio::spawn(watch_for_withdrawal(
            heard_from,
            from,
            events.clone(),
        )));
        Self {
            request,
            reply_to,
            from,
            _watching: watching,
        }
    }
}

pub(crate) struct WithdrawalWatch(JoinHandle<()>);

impl Drop for WithdrawalWatch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) struct Offer {
    pub(crate) secret: OneTimeSecret,
    pub(crate) port: u16,
    pub(crate) code: String,
}

pub(crate) struct PairingWindow {
    pub(crate) id: u64,
    pub(crate) waiting: Option<JoinAttempt>,
    pub(crate) offer: Offer,
    pub(crate) closes_at: SystemTime,
    pub(crate) beacons: LaptopPairingBeacons,
    dialed: mpsc::Sender<(TcpStream, SocketAddr)>,
    dialed_at: HashMap<SocketAddr, Instant>,
    task: JoinHandle<()>,
}

impl PairingWindow {
    pub(crate) fn open(
        id: u64,
        listener: TcpListener,
        identity: &Identity,
        offer: Offer,
        events: mpsc::Sender<HubEvent>,
    ) -> Self {
        let identity = Identity::from_private(*identity.private_bytes());
        let secret = offer.secret.clone();
        let beacons = LaptopPairingBeacons::new(&secret);
        let (dialed, mut dialed_out) = mpsc::channel(DIALED_QUEUE);
        let task = tokio::spawn(async move {
            let attempt = time::timeout(
                PAIRING_OPEN_FOR,
                first_join(&listener, &mut dialed_out, &identity, &secret, &events),
            )
            .await;
            let event = match attempt {
                Ok(attempt) => HubEvent::JoinRequested(Box::new(attempt)),
                Err(_) => HubEvent::PairingExpired { window: id },
            };
            events.send(event).await.ok();
        });
        Self {
            id,
            waiting: None,
            offer,
            closes_at: SystemTime::now() + PAIRING_OPEN_FOR,
            beacons,
            dialed,
            dialed_at: HashMap::new(),
            task,
        }
    }

    pub(crate) fn hold(&mut self, attempt: JoinAttempt) {
        self.task.abort();
        self.waiting = Some(attempt);
    }

    pub(crate) fn dial_answerer(&mut self, at: SocketAddr) {
        let now = Instant::now();
        let dialed_lately = self
            .dialed_at
            .get(&at)
            .is_some_and(|&dialed| now < dialed + REDIAL_AFTER);
        if self.waiting.is_some() || dialed_lately {
            return;
        }
        self.dialed_at.insert(at, now);
        log::info!("a device holding the pairing code answered from {at}: dialing it");
        let dialed = self.dialed.clone();
        tokio::spawn(async move {
            match time::timeout(HANDSHAKE_TIMEOUT, TcpStream::connect(at)).await {
                Ok(Ok(stream)) => {
                    dialed.send((stream, at)).await.ok();
                }
                Ok(Err(error)) => log::info!("couldn't reach the pairing device at {at}: {error}"),
                Err(_) => log::info!("the pairing device at {at} didn't answer the dial"),
            }
        });
    }
}

impl Drop for PairingWindow {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn first_join(
    listener: &TcpListener,
    dialed: &mut mpsc::Receiver<(TcpStream, SocketAddr)>,
    identity: &Identity,
    secret: &OneTimeSecret,
    events: &mpsc::Sender<HubEvent>,
) -> JoinAttempt {
    loop {
        let (mut stream, peer) = tokio::select! {
            joined = accepted(|| listener.accept()) => joined,
            Some(reached) = dialed.recv() => reached,
        };
        let Ok(local) = stream.local_addr() else {
            continue;
        };
        let mut records = RecordReader::default();
        let Ok(message) = read_record_in_time(&mut stream, &mut records).await else {
            continue;
        };
        if let Ok(request) = JoinRequest::read(identity, secret, &message) {
            let from = Route::Network {
                peer,
                local: local.ip(),
            };
            return JoinAttempt::new(request, Box::new(stream), from, events);
        }
    }
}

async fn watch_for_withdrawal(
    mut heard_from: ReadHalf<Carrier>,
    from: Route,
    events: mpsc::Sender<HubEvent>,
) {
    heard_from.read_u8().await.ok();
    events.send(HubEvent::JoinWithdrawn { from }).await.ok();
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpStream;

    use super::*;

    const QUIET_FOR: Duration = Duration::from_millis(300);

    async fn watched_pair() -> (TcpStream, mpsc::Receiver<HubEvent>, JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bound");
        let address = listener.local_addr().expect("an address");
        let device = TcpStream::connect(address).await.expect("connected");
        let (laptop, _) = listener.accept().await.expect("accepted");
        let carrier: Carrier = Box::new(laptop);
        let (heard_from, _reply_to) = tokio::io::split(carrier);
        let (events, heard) = mpsc::channel(1);
        let watch = tokio::spawn(watch_for_withdrawal(heard_from, Route::Bluetooth, events));
        (device, heard, watch)
    }

    #[tokio::test]
    async fn a_device_still_waiting_is_not_taken_for_gone() {
        let (_device, mut heard, _watch) = watched_pair().await;
        assert!(time::timeout(QUIET_FOR, heard.recv()).await.is_err());
    }

    #[tokio::test]
    async fn a_device_that_closes_has_withdrawn() {
        let (mut device, mut heard, _watch) = watched_pair().await;
        device.shutdown().await.expect("closed");
        let event = time::timeout(QUIET_FOR, heard.recv())
            .await
            .expect("in time");
        assert!(matches!(event, Some(HubEvent::JoinWithdrawn { .. })));
    }
}
