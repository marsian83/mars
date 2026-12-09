use std::net::SocketAddr;
use std::time::SystemTime;

use mars_link_proto::PairingCode;
use mars_link_proto::PublicKey;
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::oneshot;

use super::DeviceView;
use super::JoinFailed;
use super::PairingUnavailable;
use super::joining::Joined;
use crate::beacon_sockets::Heard;
use crate::carrier::Carrier;
use crate::carrier::Route;
use crate::carrier::Via;
use crate::connections::Dialed;
use crate::connections::Initiation;
use crate::connections::LinkReply;
use crate::lane::Lane;
use crate::lane::LaneKind;
use crate::link_task::LinkId;
use crate::pairing_window::JoinAttempt;

pub(crate) enum HubEvent {
    NetworksChanged {
        place: Option<String>,
    },
    LookNow,
    Datagram {
        bytes: Vec<u8>,
        from: SocketAddr,
        heard: Heard,
    },
    Initiation(Initiation),
    BluetoothOpened(Initiation),
    Dialed(Dialed),
    DialFailed {
        peer: PublicKey,
        via: Via,
    },
    Message {
        peer: PublicKey,
        message: Vec<u8>,
        room: OwnedSemaphorePermit,
    },
    LinkClosed {
        peer: PublicKey,
        via: Via,
        id: LinkId,
    },
    JoinRequested(Box<JoinAttempt>),
    JoinWithdrawn {
        from: Route,
    },
    PairingExpired {
        window: u64,
    },
    Joined(Joined),
    Command(Command),
}

pub(crate) enum Command {
    Devices(oneshot::Sender<Vec<DeviceView>>),
    StartPairing(oneshot::Sender<Result<String, PairingUnavailable>>),
    AnswerPairing {
        accept: bool,
        reply: oneshot::Sender<bool>,
    },
    CancelPairing(oneshot::Sender<()>),
    PairingClosesAt(oneshot::Sender<Option<SystemTime>>),
    Join {
        code: PairingCode,
        description: Vec<u8>,
        reply: oneshot::Sender<Result<DeviceView, JoinFailed>>,
    },
    Forget {
        key: PublicKey,
        reply: oneshot::Sender<bool>,
    },
    Send {
        key: PublicKey,
        message: Vec<u8>,
        reply: oneshot::Sender<bool>,
    },
    Lane {
        key: PublicKey,
        kind: LaneKind,
        reply: oneshot::Sender<Option<Lane>>,
    },
    OpenCarried {
        peer: PublicKey,
        carrier: Carrier,
        route: Route,
        reply: LinkReply,
    },
    OfferJoinCarrier {
        carrier: Carrier,
        reply: oneshot::Sender<bool>,
    },
    JoinReaching(oneshot::Sender<bool>),
    SetDirectGroupInterface(Option<String>),
}
