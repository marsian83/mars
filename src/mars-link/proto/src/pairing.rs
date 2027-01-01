use snow::Builder;
use snow::HandshakeState;

use crate::kdf::KEY_LEN;
use crate::kdf::derive_key;
use crate::keys::Identity;
use crate::keys::OneTimeSecret;
use crate::keys::PairSecret;
use crate::keys::PublicKey;
use crate::pairing_code::PairingCode;
use crate::random::random_bytes;

const PATTERN: &str = "Noise_IKpsk1_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"mars-link pairing 1";
const PAIR_SECRET_LABEL: &[u8] = b"mars-link pair secret";
const MAX_NAME_LEN: usize = 64;
const MAX_NAME_CHARS: usize = MAX_NAME_LEN;
const MAX_DESCRIPTION_LEN: usize = 2048;
const MAX_MESSAGE_LEN: usize = 4096;
const DESCRIPTION_MARK: u8 = 0;

#[derive(Debug, thiserror::Error)]
pub enum PairingError {
    #[error("not sealed with this pairing code")]
    Rejected,
    #[error("the pairing message carries no name")]
    Malformed,
}

pub struct Paired {
    pub peer: PublicKey,
    pub peer_name: String,
    pub secret: PairSecret,
}

pub struct Joining {
    handshake: HandshakeState,
    contribution: [u8; KEY_LEN],
}

impl Joining {
    #[must_use]
    pub fn start(me: &Identity, code: &PairingCode, name: &str) -> (Self, Vec<u8>) {
        Self::start_described(me, code, name, &[])
    }

    #[must_use]
    pub fn start_described(
        me: &Identity,
        code: &PairingCode,
        name: &str,
        description: &[u8],
    ) -> (Self, Vec<u8>) {
        let mut handshake = builder(me, &code.secret)
            .remote_public_key(code.laptop.as_bytes())
            .and_then(Builder::build_initiator)
            .expect("IK with the laptop's key builds an initiator");
        let contribution = random_bytes();
        let message = write(&mut handshake, &contribution, name, description);
        (
            Self {
                handshake,
                contribution,
            },
            message,
        )
    }

    pub fn finish(mut self, reply: &[u8]) -> Result<Paired, PairingError> {
        let (laptop_contribution, laptop_name, _) = read(&mut self.handshake, reply)?;
        let laptop = remote_key(&self.handshake);
        Ok(Paired {
            peer: laptop,
            peer_name: laptop_name,
            secret: pair_secret(&self.handshake, &self.contribution, &laptop_contribution),
        })
    }
}

pub struct JoinRequest {
    handshake: HandshakeState,
    device: PublicKey,
    device_name: String,
    device_description: Vec<u8>,
    device_contribution: [u8; KEY_LEN],
}

impl JoinRequest {
    pub fn read(
        me: &Identity,
        secret: &OneTimeSecret,
        message: &[u8],
    ) -> Result<Self, PairingError> {
        let mut handshake = builder(me, secret)
            .build_responder()
            .expect("IK with a local key builds a responder");
        let (device_contribution, device_name, device_description) = read(&mut handshake, message)?;
        Ok(Self {
            device: remote_key(&handshake),
            handshake,
            device_name,
            device_description,
            device_contribution,
        })
    }

    #[must_use]
    pub fn device(&self) -> PublicKey {
        self.device
    }

    #[must_use]
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    #[must_use]
    pub fn device_description(&self) -> &[u8] {
        &self.device_description
    }

    #[must_use]
    pub fn accept(mut self, laptop_name: &str) -> (Vec<u8>, Paired) {
        let contribution = random_bytes();
        let reply = write(&mut self.handshake, &contribution, laptop_name, &[]);
        let paired = Paired {
            peer: self.device,
            secret: pair_secret(&self.handshake, &self.device_contribution, &contribution),
            peer_name: self.device_name,
        };
        (reply, paired)
    }
}

fn builder<'keys>(me: &'keys Identity, secret: &'keys OneTimeSecret) -> Builder<'keys> {
    Builder::new(
        PATTERN
            .parse()
            .expect("the pairing pattern is a valid Noise name"),
    )
    .local_private_key(me.private_bytes())
    .and_then(|builder| builder.psk(1, secret.as_bytes()))
    .and_then(|builder| builder.prologue(PROLOGUE))
    .expect("a 32-byte key and a short prologue are accepted")
}

fn write(
    handshake: &mut HandshakeState,
    contribution: &[u8; KEY_LEN],
    name: &str,
    description: &[u8],
) -> Vec<u8> {
    let mut payload = contribution.to_vec();
    payload.extend_from_slice(shortened(name).as_bytes());
    if !description.is_empty() && description.len() <= MAX_DESCRIPTION_LEN {
        payload.push(DESCRIPTION_MARK);
        payload.extend_from_slice(description);
    }
    let mut message = vec![0; MAX_MESSAGE_LEN];
    let written = handshake
        .write_message(&payload, &mut message)
        .expect("a contribution, a short name and a short description fit one message");
    message.truncate(written);
    message
}

fn read(
    handshake: &mut HandshakeState,
    message: &[u8],
) -> Result<([u8; KEY_LEN], String, Vec<u8>), PairingError> {
    let mut payload = vec![0; MAX_MESSAGE_LEN];
    let length = handshake
        .read_message(message, &mut payload)
        .map_err(|_| PairingError::Rejected)?;
    payload.truncate(length);
    if payload.len() < KEY_LEN {
        return Err(PairingError::Malformed);
    }
    let mut name = payload.split_off(KEY_LEN);
    let description = match name.iter().position(|&byte| byte == DESCRIPTION_MARK) {
        Some(mark) => name.split_off(mark).split_off(1),
        None => Vec::new(),
    };
    let contribution = payload
        .try_into()
        .expect("the payload was cut to exactly one contribution");
    let name = String::from_utf8(name).map_err(|_| PairingError::Malformed)?;
    let name = cleaned_name(&name).ok_or(PairingError::Malformed)?;
    Ok((contribution, name, description))
}

#[must_use]
pub fn cleaned_name(name: &str) -> Option<String> {
    let visible: String = name
        .chars()
        .filter(|character| !is_hidden(*character))
        .collect();
    let name: String = visible.trim().chars().take(MAX_NAME_CHARS).collect();
    (!name.is_empty()).then_some(name)
}

fn is_hidden(character: char) -> bool {
    character.is_control()
        || matches!(character,
            '\u{00ad}' | '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}'
                | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

fn shortened(name: &str) -> &str {
    let name = name
        .split(char::from(DESCRIPTION_MARK))
        .next()
        .unwrap_or_default();
    let mut end = name.len().min(MAX_NAME_LEN);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

fn remote_key(handshake: &HandshakeState) -> PublicKey {
    let key = handshake
        .get_remote_static()
        .expect("IK carries the device's key in its first message");
    PublicKey::from_bytes(key.try_into().expect("a Curve25519 key is 32 bytes"))
}

fn pair_secret(
    handshake: &HandshakeState,
    device_contribution: &[u8; KEY_LEN],
    laptop_contribution: &[u8; KEY_LEN],
) -> PairSecret {
    let mut contributions = device_contribution.to_vec();
    contributions.extend_from_slice(laptop_contribution);
    PairSecret::from_bytes(derive_key(
        &contributions,
        Some(handshake.get_handshake_hash()),
        &[PAIR_SECRET_LABEL],
    ))
}
