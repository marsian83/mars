use mars_link_proto::PublicKey;

#[derive(Debug)]
pub enum Notice {
    DevicesChanged,
    PairingRequest {
        name: String,
        device: PublicKey,
        description: Vec<u8>,
    },
    PairingEnded,
    PairingCodeChanged {
        code: String,
    },
    Message {
        peer: PublicKey,
        message: Vec<u8>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum PairingUnavailable {
    #[error("this machine is on no local network")]
    NoNetwork,
    #[error("no free port to listen on: {0}")]
    NoPort(std::io::Error),
}
