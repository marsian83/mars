use crate::Guid;
use crate::ucs2;

const HEADER_BYTES: usize = 4;
const END: u8 = 0x7f;
const END_ENTIRE: u8 = 0xff;
const END_INSTANCE: u8 = 0x01;
const MEDIA: u8 = 0x04;
const HARD_DRIVE: u8 = 0x01;
const FILE_PATH: u8 = 0x04;
const HARD_DRIVE_DATA_BYTES: usize = 38;
const GPT_FORMAT: u8 = 0x02;
const GUID_SIGNATURE: u8 = 0x02;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePath {
    nodes: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub kind: u8,
    pub subtype: u8,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardDrive {
    pub partition_number: u32,
    pub start_lba: u64,
    pub size_lba: u64,
    pub partition_guid: Option<Guid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderLocation {
    pub partition: HardDrive,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DevicePathFault {
    #[error("a node runs past the end of the path")]
    NodePastEnd,
    #[error("a node shorter than its own header")]
    NodeTooShort,
    #[error("no end node")]
    NoEnd,
    #[error("bytes after the end node")]
    BytesAfterEnd,
    #[error("a hard drive node of the wrong size")]
    HardDriveSize,
    #[error("a file path that isn't a terminated UCS-2 string")]
    FilePath,
}

impl DevicePath {
    pub fn parse(bytes: &[u8]) -> Result<Self, DevicePathFault> {
        let mut nodes = Vec::new();
        let mut rest = bytes;
        loop {
            let Some((header, _)) = rest.split_first_chunk::<HEADER_BYTES>() else {
                return Err(DevicePathFault::NoEnd);
            };
            let length = usize::from(u16::from_le_bytes([header[2], header[3]]));
            if length < HEADER_BYTES {
                return Err(DevicePathFault::NodeTooShort);
            }
            let (raw, after) = rest
                .split_at_checked(length)
                .ok_or(DevicePathFault::NodePastEnd)?;
            let node = Node {
                kind: header[0],
                subtype: header[1],
                data: raw[HEADER_BYTES..].to_vec(),
            };
            node.check()?;
            let ends = node.kind == END && node.subtype == END_ENTIRE;
            nodes.push(node);
            rest = after;
            if ends {
                break;
            }
        }
        if rest.is_empty() {
            Ok(Self { nodes })
        } else {
            Err(DevicePathFault::BytesAfterEnd)
        }
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for node in &self.nodes {
            let length = u16::try_from(HEADER_BYTES + node.data.len())
                .expect("a parsed node's length came from a u16");
            bytes.push(node.kind);
            bytes.push(node.subtype);
            bytes.extend_from_slice(&length.to_le_bytes());
            bytes.extend_from_slice(&node.data);
        }
        bytes
    }

    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    #[must_use]
    pub fn loader(&self) -> Option<LoaderLocation> {
        let first_instance = self.nodes.iter().take_while(|node| node.kind != END);
        let mut partition = None;
        let mut path = String::new();
        for node in first_instance {
            if let Some(hard_drive) = node.hard_drive() {
                partition.get_or_insert(hard_drive);
            } else if partition.is_some()
                && let Some(piece) = node.file_path()
            {
                path.push_str(&piece);
            }
        }
        Some(LoaderLocation {
            partition: partition?,
            path,
        })
    }
}

impl Node {
    fn check(&self) -> Result<(), DevicePathFault> {
        match (self.kind, self.subtype) {
            (MEDIA, HARD_DRIVE) if self.data.len() != HARD_DRIVE_DATA_BYTES => {
                Err(DevicePathFault::HardDriveSize)
            }
            (MEDIA, FILE_PATH) if ucs2::until_nul(&self.data).is_none() => {
                Err(DevicePathFault::FilePath)
            }
            (END, END_ENTIRE | END_INSTANCE) if !self.data.is_empty() => {
                Err(DevicePathFault::NodeTooShort)
            }
            _ => Ok(()),
        }
    }

    #[must_use]
    pub fn hard_drive(&self) -> Option<HardDrive> {
        if (self.kind, self.subtype) != (MEDIA, HARD_DRIVE) {
            return None;
        }
        let data = &self.data;
        let mut signature = [0; 16];
        signature.copy_from_slice(&data[20..36]);
        let is_gpt = data[36] == GPT_FORMAT && data[37] == GUID_SIGNATURE;
        Some(HardDrive {
            partition_number: u32::from_le_bytes([data[0], data[1], data[2], data[3]]),
            start_lba: u64_at(data, 4),
            size_lba: u64_at(data, 12),
            partition_guid: is_gpt.then(|| Guid::from_bytes(signature)),
        })
    }

    #[must_use]
    pub fn file_path(&self) -> Option<String> {
        if (self.kind, self.subtype) != (MEDIA, FILE_PATH) {
            return None;
        }
        ucs2::until_nul(&self.data).map(|units| String::from_utf16_lossy(&units))
    }
}

fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    let mut raw = [0; 8];
    raw.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(raw)
}
