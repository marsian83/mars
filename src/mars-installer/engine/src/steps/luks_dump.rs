use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use serde::Deserialize;

use super::StepError;
use super::StepErrorCode;
use super::tool;
use crate::runner::Runner;
use crate::runner::ToolCall;

pub(crate) const CRYPTSETUP: &str = "/usr/bin/cryptsetup";
pub(crate) const LUKS_READ_TIMEOUT: Duration = Duration::from_secs(30);
const LAST_SLOT: u8 = 31;
const CRYPT_SEGMENT: &str = "crypt";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuksHeader {
    pub slots: BTreeMap<u8, String>,
    pub tokens: Vec<LuksToken>,
    pub cipher: String,
    pub sector_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuksToken {
    pub kind: String,
    pub slots: BTreeSet<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LuksDumpFault {
    #[error("the metadata is not the JSON cryptsetup writes: {0}")]
    NotMetadata(String),
    #[error("a key slot named {0}")]
    BadSlot(String),
    #[error("not exactly one data segment")]
    Segments,
}

#[derive(Deserialize)]
struct Metadata {
    keyslots: BTreeMap<String, Keyslot>,
    tokens: BTreeMap<String, Token>,
    segments: BTreeMap<String, Segment>,
}

#[derive(Deserialize)]
struct Keyslot {
    kdf: Kdf,
}

#[derive(Deserialize)]
struct Kdf {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Token {
    #[serde(rename = "type")]
    kind: String,
    keyslots: Vec<String>,
}

#[derive(Deserialize)]
struct Segment {
    #[serde(rename = "type")]
    kind: String,
    encryption: String,
    sector_size: u64,
}

impl LuksHeader {
    pub fn parse(json: &[u8]) -> Result<Self, LuksDumpFault> {
        let metadata: Metadata = serde_json::from_slice(json)
            .map_err(|error| LuksDumpFault::NotMetadata(error.to_string()))?;
        let mut slots = BTreeMap::new();
        for (name, keyslot) in metadata.keyslots {
            slots.insert(slot_number(&name)?, keyslot.kdf.kind);
        }
        let mut tokens = Vec::new();
        for token in metadata.tokens.into_values() {
            let token_slots = token
                .keyslots
                .iter()
                .map(|name| slot_number(name))
                .collect::<Result<BTreeSet<u8>, _>>()?;
            tokens.push(LuksToken {
                kind: token.kind,
                slots: token_slots,
            });
        }
        let mut segments = metadata.segments.into_values();
        let (Some(segment), None) = (segments.next(), segments.next()) else {
            return Err(LuksDumpFault::Segments);
        };
        if segment.kind != CRYPT_SEGMENT {
            return Err(LuksDumpFault::Segments);
        }
        Ok(Self {
            slots,
            tokens,
            cipher: segment.encryption,
            sector_bytes: segment.sector_size,
        })
    }

    #[must_use]
    pub fn slot_numbers(&self) -> BTreeSet<u8> {
        self.slots.keys().copied().collect()
    }
}

fn slot_number(name: &str) -> Result<u8, LuksDumpFault> {
    let digits_only = !name.is_empty() && name.bytes().all(|digit| digit.is_ascii_digit());
    name.parse()
        .ok()
        .filter(|number| digits_only && *number <= LAST_SLOT)
        .ok_or_else(|| LuksDumpFault::BadSlot(name.to_owned()))
}

pub(crate) async fn read_header<R: Runner>(
    runner: &R,
    device: &str,
    effect_if_not: &DiskEffect,
) -> Result<LuksHeader, StepError> {
    let call = ToolCall::new(
        CRYPTSETUP,
        &["luksDump", "--dump-json-metadata", device],
        LUKS_READ_TIMEOUT,
    );
    let output = tool::succeeded(runner, &call, effect_if_not).await?;
    LuksHeader::parse(&output.stdout).map_err(|fault| {
        StepError::new(StepErrorCode::VerifyFailed, effect_if_not.clone())
            .about(format!("{call}: {fault}"))
    })
}
