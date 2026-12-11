use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::layout::Position;
use crate::transfers::AppUpdate;
use crate::transfers::ClipboardCopy;
use crate::transfers::FileInfo;
use crate::transfers::Purpose;
use crate::transfers::TransferId;

pub const OFFER: &str = "mars.file.offer";
pub const ANSWER: &str = "mars.file.answer";
pub const ACK: &str = "mars.file.ack";
pub const CANCEL: &str = "mars.file.cancel";
pub const PACKET_TYPES: &[&str] = &[OFFER, ANSWER, ACK, CANCEL];

const DATA_TAG: u8 = 0;
const TYPE_MARK: &[u8] = b"\"mars.file.";
const TRANSFER_BYTES: usize = 8;
const FILE_BYTES: usize = 4;
const OFFSET_BYTES: usize = 8;
pub(crate) const DATA_HEADER_LEN: usize = 1 + TRANSFER_BYTES + FILE_BYTES + OFFSET_BYTES;
pub(crate) const CHUNK_DATA_BYTES: u64 = 65_472;

pub(crate) const REFUSED_SPACE: &str = "space";
pub(crate) const REFUSED_DECLINED: &str = "declined";
pub(crate) const CANCELED: &str = "canceled";
pub(crate) const FAILED: &str = "failed";
pub(crate) const UNKNOWN: &str = "unknown";
pub(crate) const STALLED: &str = "stalled";

#[derive(Debug, thiserror::Error)]
pub(crate) enum WireError {
    #[error("a file packet that doesn't parse: {0}")]
    Json(#[from] serde_json::Error),
    #[error("a data chunk shorter than its header")]
    ShortChunk,
    #[error("a file index past 2^32")]
    FileIndex,
}

#[derive(Serialize, Deserialize)]
struct Packet<B> {
    id: u64,
    #[serde(rename = "type")]
    kind: String,
    body: B,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Offer {
    pub(crate) transfer: TransferId,
    pub(crate) files: Vec<FileInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) app: Option<AppUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) clipboard: Option<ClipboardCopy>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Answer {
    pub(crate) transfer: TransferId,
    pub(crate) accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) refused: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) free: Option<u64>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Ack {
    pub(crate) transfer: TransferId,
    pub(crate) file: u32,
    pub(crate) offset: u64,
    #[serde(default)]
    pub(crate) resend: bool,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Cancel {
    pub(crate) transfer: TransferId,
    #[serde(default)]
    pub(crate) reason: String,
}

pub(crate) struct Chunk {
    pub(crate) transfer: TransferId,
    pub(crate) file: usize,
    pub(crate) offset: u64,
    pub(crate) data: Vec<u8>,
}

pub(crate) enum Message {
    Offer(Offer),
    Answer(Answer),
    Ack(Ack),
    Cancel(Cancel),
    Chunk(Chunk),
}

impl Message {
    pub(crate) fn transfer(&self) -> TransferId {
        match self {
            Self::Offer(offer) => offer.transfer,
            Self::Answer(answer) => answer.transfer,
            Self::Ack(ack) => ack.transfer,
            Self::Cancel(cancel) => cancel.transfer,
            Self::Chunk(chunk) => chunk.transfer,
        }
    }
}

#[derive(Deserialize)]
struct Untyped {
    #[serde(rename = "type")]
    kind: String,
    body: Value,
}

pub(crate) fn read(message: &[u8]) -> Option<Result<Message, WireError>> {
    if message.first() == Some(&DATA_TAG) {
        return Some(read_chunk(message));
    }
    memchr::memmem::find(message, TYPE_MARK)?;
    let packet: Untyped = match serde_json::from_slice(message) {
        Ok(packet) => packet,
        Err(error) => return Some(Err(error.into())),
    };
    let parsed = match packet.kind.as_str() {
        OFFER => body(packet.body).map(Message::Offer),
        ANSWER => body(packet.body).map(Message::Answer),
        ACK => body(packet.body).map(Message::Ack),
        CANCEL => body(packet.body).map(Message::Cancel),
        _ => return None,
    };
    Some(parsed)
}

fn body<T: DeserializeOwned>(body: Value) -> Result<T, WireError> {
    Ok(serde_json::from_value(body)?)
}

fn read_chunk(message: &[u8]) -> Result<Message, WireError> {
    let header = message
        .get(1..DATA_HEADER_LEN)
        .ok_or(WireError::ShortChunk)?;
    let (transfer, rest) = header.split_at(TRANSFER_BYTES);
    let (file, offset) = rest.split_at(FILE_BYTES);
    let file = u32::from_be_bytes(file.try_into().map_err(|_| WireError::ShortChunk)?);
    Ok(Message::Chunk(Chunk {
        transfer: TransferId(u64::from_be_bytes(
            transfer.try_into().map_err(|_| WireError::ShortChunk)?,
        )),
        file: usize::try_from(file).map_err(|_| WireError::FileIndex)?,
        offset: u64::from_be_bytes(offset.try_into().map_err(|_| WireError::ShortChunk)?),
        data: message[DATA_HEADER_LEN..].to_vec(),
    }))
}

pub(crate) fn chunk_message(
    transfer: TransferId,
    file: u32,
    offset: u64,
    length: usize,
) -> Vec<u8> {
    let mut message = vec![0; DATA_HEADER_LEN + length];
    message[0] = DATA_TAG;
    message[1..=TRANSFER_BYTES].copy_from_slice(&transfer.0.to_be_bytes());
    let file_end = 1 + TRANSFER_BYTES + FILE_BYTES;
    message[1 + TRANSFER_BYTES..file_end].copy_from_slice(&file.to_be_bytes());
    message[file_end..DATA_HEADER_LEN].copy_from_slice(&offset.to_be_bytes());
    message
}

pub(crate) fn offer(transfer: TransferId, files: &[FileInfo], purpose: &Purpose) -> Vec<u8> {
    let (app, clipboard) = match purpose {
        Purpose::Files => (None, None),
        Purpose::AppUpdate(app) => (Some(app.clone()), None),
        Purpose::Clipboard(copy) => (None, Some(*copy)),
    };
    packet(
        OFFER,
        &Offer {
            transfer,
            files: files.to_vec(),
            app,
            clipboard,
        },
    )
}

pub(crate) fn purpose(app: Option<AppUpdate>, clipboard: Option<ClipboardCopy>) -> Purpose {
    match (app, clipboard) {
        (Some(app), _) => Purpose::AppUpdate(app),
        (None, Some(copy)) => Purpose::Clipboard(copy),
        (None, None) => Purpose::Files,
    }
}

pub(crate) fn answer(transfer: TransferId, refusal: Option<(&str, Option<u64>)>) -> Vec<u8> {
    packet(
        ANSWER,
        &Answer {
            transfer,
            accepted: refusal.is_none(),
            refused: refusal.map(|(reason, _)| reason.to_owned()),
            free: refusal.and_then(|(_, free)| free),
        },
    )
}

pub(crate) fn ack(transfer: TransferId, at: Position, resend: bool) -> Vec<u8> {
    packet(
        ACK,
        &Ack {
            transfer,
            file: u32::try_from(at.file).unwrap_or(u32::MAX),
            offset: at.offset,
            resend,
        },
    )
}

pub(crate) fn cancel(transfer: TransferId, reason: &str) -> Vec<u8> {
    packet(
        CANCEL,
        &Cancel {
            transfer,
            reason: reason.to_owned(),
        },
    )
}

fn packet<B: Serialize>(kind: &str, body: B) -> Vec<u8> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let packet = Packet {
        id: u64::try_from(millis).unwrap_or(u64::MAX),
        kind: kind.to_owned(),
        body,
    };
    serde_json::to_vec(&packet).expect("a file packet always serialises")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_reads_back() {
        let mut message = chunk_message(TransferId(77), 3, 1 << 40, 5);
        message[DATA_HEADER_LEN..].copy_from_slice(b"hello");
        let Some(Ok(Message::Chunk(chunk))) = read(&message) else {
            panic!("not a chunk");
        };
        assert_eq!(chunk.transfer, TransferId(77));
        assert_eq!((chunk.file, chunk.offset), (3, 1 << 40));
        assert_eq!(chunk.data, b"hello");
    }

    #[test]
    fn other_packets_are_left_alone() {
        assert!(read(br#"{"id":1,"type":"kdeconnect.ping","body":{}}"#).is_none());
        assert!(
            read(br#"{"id":1,"type":"mars.clipboard","body":{"text":"\"mars.file.offer"}}"#)
                .is_none()
        );
        let cancel = cancel(TransferId(5), CANCELED);
        assert!(matches!(read(&cancel), Some(Ok(Message::Cancel(_)))));
    }

    #[test]
    fn a_clipboard_offer_says_so_and_a_plain_one_stays_plain() {
        let copy = ClipboardCopy {
            timestamp: 42,
            connect: true,
        };
        let files = [FileInfo {
            name: "clipboard.png".to_owned(),
            size: 3,
            mime: "image/png".to_owned(),
        }];
        let Some(Ok(Message::Offer(told))) =
            read(&offer(TransferId(9), &files, &Purpose::Clipboard(copy)))
        else {
            panic!("not an offer");
        };
        assert_eq!(told.clipboard, Some(copy));
        let plain = offer(TransferId(9), &files, &Purpose::Files);
        assert!(!String::from_utf8_lossy(&plain).contains("\"clipboard\":"));
    }
}
