use serde::Deserialize;
use serde::Serialize;

use crate::hex;

const ATTRIBUTES_BYTES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Attributes(pub u32);

impl Attributes {
    pub const NON_VOLATILE: u32 = 0x1;
    pub const BOOTSERVICE_ACCESS: u32 = 0x2;
    pub const RUNTIME_ACCESS: u32 = 0x4;
    pub const STORED: Self =
        Self(Self::NON_VOLATILE | Self::BOOTSERVICE_ACCESS | Self::RUNTIME_ACCESS);
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Variable {
    pub attributes: Attributes,
    #[serde(with = "hex")]
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an efivarfs file shorter than its attributes")]
pub struct Truncated;

impl Variable {
    #[must_use]
    pub fn stored(data: Vec<u8>) -> Self {
        Self {
            attributes: Attributes::STORED,
            data,
        }
    }

    pub fn from_efivarfs(bytes: &[u8]) -> Result<Self, Truncated> {
        let (attributes, data) = bytes
            .split_first_chunk::<ATTRIBUTES_BYTES>()
            .ok_or(Truncated)?;
        Ok(Self {
            attributes: Attributes(u32::from_le_bytes(*attributes)),
            data: data.to_vec(),
        })
    }

    #[must_use]
    pub fn to_efivarfs(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(ATTRIBUTES_BYTES + self.data.len());
        bytes.extend_from_slice(&self.attributes.0.to_le_bytes());
        bytes.extend_from_slice(&self.data);
        bytes
    }
}
