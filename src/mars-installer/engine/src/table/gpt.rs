use std::fmt;

use super::Guid;
use super::bytes::le_u32;
use super::bytes::le_u64;

const SIGNATURE: &[u8; 8] = b"EFI PART";
const MIN_HEADER_SIZE: u32 = 92;
const MIN_ENTRY_SIZE: u32 = 128;
const ENTRY_ALIGN: u32 = 8;
const MAX_ENTRIES_BYTES: u64 = 1024 * 1024;
const NAME_BYTES: usize = 72;
const MIN_SECTOR_BYTES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpt {
    pub disk_guid: Guid,
    pub first_usable_lba: u64,
    pub last_usable_lba: u64,
    pub entries: Vec<GptEntry>,
    pub hybrid_mbr: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptEntry {
    pub number: u32,
    pub type_guid: Guid,
    pub unique_guid: Guid,
    pub first_lba: u64,
    pub last_lba: u64,
    pub attributes: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GptDamage {
    #[error("a protective MBR with no GPT header behind it")]
    NoHeader,
    #[error("the {copy} GPT header is not valid: {why}")]
    BadHeader { copy: GptCopy, why: HeaderFault },
    #[error("the {copy} GPT entries don't match their checksum")]
    BadEntries { copy: GptCopy },
    #[error("the two GPT copies differ")]
    CopiesDiffer,
    #[error("partition {number} lies outside the usable area")]
    OutOfRange { number: u32 },
    #[error("partitions {first} and {second} overlap")]
    Overlap { first: u32, second: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GptCopy {
    Primary,
    Backup,
}

impl fmt::Display for GptCopy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Primary => "primary",
            Self::Backup => "backup",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HeaderFault {
    #[error("no signature")]
    Signature,
    #[error("impossible header size")]
    Size,
    #[error("checksum mismatch")]
    Checksum,
    #[error("it doesn't say where it is")]
    WrongPlace,
    #[error("impossible entry array")]
    EntryArray,
    #[error("impossible usable area")]
    UsableArea,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Header {
    pub(super) my_lba: u64,
    alternate_lba: u64,
    first_usable_lba: u64,
    last_usable_lba: u64,
    disk_guid: Guid,
    pub(super) entries_lba: u64,
    entry_count: u32,
    entry_size: u32,
    entries_crc: u32,
}

impl Header {
    pub(super) fn entries_bytes(&self) -> u64 {
        u64::from(self.entry_count) * u64::from(self.entry_size)
    }

    fn same_layout_as(&self, other: &Self) -> bool {
        self.first_usable_lba == other.first_usable_lba
            && self.last_usable_lba == other.last_usable_lba
            && self.disk_guid == other.disk_guid
            && self.entry_count == other.entry_count
            && self.entry_size == other.entry_size
            && self.entries_crc == other.entries_crc
    }
}

pub(super) fn parse_header(
    sector: &[u8],
    copy: GptCopy,
    at_lba: u64,
    last_lba: u64,
) -> Result<Header, GptDamage> {
    let fault = |why| GptDamage::BadHeader { copy, why };
    if sector.len() < MIN_SECTOR_BYTES || sector.get(..8) != Some(SIGNATURE.as_slice()) {
        return Err(fault(HeaderFault::Signature));
    }
    let header_size = le_u32(sector, 12);
    let Some(header_bytes) = usize::try_from(header_size)
        .ok()
        .filter(|size| header_size >= MIN_HEADER_SIZE && *size <= sector.len())
        .map(|size| &sector[..size])
    else {
        return Err(fault(HeaderFault::Size));
    };
    let mut zeroed = header_bytes.to_vec();
    zeroed[16..20].fill(0);
    if crc32fast::hash(&zeroed) != le_u32(sector, 16) {
        return Err(fault(HeaderFault::Checksum));
    }
    let header = Header {
        my_lba: le_u64(sector, 24),
        alternate_lba: le_u64(sector, 32),
        first_usable_lba: le_u64(sector, 40),
        last_usable_lba: le_u64(sector, 48),
        disk_guid: guid_at(sector, 56),
        entries_lba: le_u64(sector, 72),
        entry_count: le_u32(sector, 80),
        entry_size: le_u32(sector, 84),
        entries_crc: le_u32(sector, 88),
    };
    if header.my_lba != at_lba {
        return Err(fault(HeaderFault::WrongPlace));
    }
    let entry_size_fits =
        header.entry_size >= MIN_ENTRY_SIZE && header.entry_size.is_multiple_of(ENTRY_ALIGN);
    if !entry_size_fits || header.entries_bytes() > MAX_ENTRIES_BYTES {
        return Err(fault(HeaderFault::EntryArray));
    }
    let sector_bytes = u64::try_from(sector.len()).map_err(|_| fault(HeaderFault::Size))?;
    let entries_end = header
        .entries_lba
        .checked_add(header.entries_bytes().div_ceil(sector_bytes))
        .ok_or(fault(HeaderFault::EntryArray))?;
    let usable_fits = header.first_usable_lba <= header.last_usable_lba
        && header.first_usable_lba >= 2
        && header.last_usable_lba < last_lba;
    if !usable_fits {
        return Err(fault(HeaderFault::UsableArea));
    }
    let entries_fit = match copy {
        GptCopy::Primary => header.entries_lba >= 2 && entries_end <= header.first_usable_lba,
        GptCopy::Backup => header.entries_lba > header.last_usable_lba && entries_end <= last_lba,
    };
    if !entries_fit {
        return Err(fault(HeaderFault::EntryArray));
    }
    Ok(header)
}

pub(super) fn parse_entries(
    header: &Header,
    bytes: &[u8],
    copy: GptCopy,
) -> Result<Vec<GptEntry>, GptDamage> {
    if crc32fast::hash(bytes) != header.entries_crc {
        return Err(GptDamage::BadEntries { copy });
    }
    let entry_size =
        usize::try_from(header.entry_size).map_err(|_| GptDamage::BadEntries { copy })?;
    let used = bytes
        .chunks_exact(entry_size)
        .zip(1..)
        .filter_map(|(raw, number)| {
            let type_guid = guid_at(raw, 0);
            (!type_guid.is_zero()).then(|| GptEntry {
                number,
                type_guid,
                unique_guid: guid_at(raw, 16),
                first_lba: le_u64(raw, 32),
                last_lba: le_u64(raw, 40),
                attributes: le_u64(raw, 48),
                name: utf16_name(&raw[56..56 + NAME_BYTES]),
            })
        });
    Ok(used.collect())
}

pub(super) fn assemble(
    primary: &Header,
    backup: &Header,
    primary_entries: Vec<GptEntry>,
    backup_entries: &[GptEntry],
    hybrid_mbr: bool,
) -> Result<Gpt, GptDamage> {
    let copies_point_at_each_other =
        primary.alternate_lba == backup.my_lba && backup.alternate_lba == primary.my_lba;
    if !copies_point_at_each_other
        || !primary.same_layout_as(backup)
        || primary_entries != backup_entries
    {
        return Err(GptDamage::CopiesDiffer);
    }
    check_ranges(primary, &primary_entries)?;
    Ok(Gpt {
        disk_guid: primary.disk_guid,
        first_usable_lba: primary.first_usable_lba,
        last_usable_lba: primary.last_usable_lba,
        entries: primary_entries,
        hybrid_mbr,
    })
}

fn check_ranges(header: &Header, entries: &[GptEntry]) -> Result<(), GptDamage> {
    for entry in entries {
        let inside = header.first_usable_lba <= entry.first_lba
            && entry.first_lba <= entry.last_lba
            && entry.last_lba <= header.last_usable_lba;
        if !inside {
            return Err(GptDamage::OutOfRange {
                number: entry.number,
            });
        }
    }
    let mut by_start: Vec<&GptEntry> = entries.iter().collect();
    by_start.sort_by_key(|entry| entry.first_lba);
    for pair in by_start.windows(2) {
        if pair[1].first_lba <= pair[0].last_lba {
            return Err(GptDamage::Overlap {
                first: pair[0].number,
                second: pair[1].number,
            });
        }
    }
    Ok(())
}

fn utf16_name(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn guid_at(bytes: &[u8], offset: usize) -> Guid {
    let mut raw = [0; 16];
    raw.copy_from_slice(&bytes[offset..offset + 16]);
    Guid::from_disk_bytes(raw)
}
