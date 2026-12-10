use std::io;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;

use sha2::Digest;
use sha2::Sha256;

use super::Gpt;
use super::GptDamage;
use super::GptEntry;
use super::bytes::le_u32;
use super::gpt;
use super::gpt::GptCopy;
use super::gpt::Header;
use super::gpt::HeaderFault;
use crate::units;

const MBR_SIGNATURE: [u8; 2] = [0x55, 0xaa];
const MBR_ENTRIES_AT: usize = 446;
const MBR_ENTRY_BYTES: usize = 16;
const MBR_TYPE_OFFSET: usize = 4;
const MBR_BOOT_FLAG_OFFSET: usize = 0;
const BOOT_FLAGS: [u8; 2] = [0x00, 0x80];
const MBR_START_OFFSET: usize = 8;
const MBR_SECTORS_OFFSET: usize = 12;
const PROTECTIVE_TYPE: u8 = 0xee;
const EDGE_BYTES: u64 = units::MIB;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionTable {
    pub kind: TableKind,
    pub sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableKind {
    Gpt(Gpt),
    DamagedGpt(GptDamage),
    Mbr(Vec<MbrEntry>),
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MbrEntry {
    pub number: u32,
    pub kind: u8,
    pub first_lba: u64,
    pub sectors: u64,
}

impl MbrEntry {
    #[must_use]
    pub fn is_extended(&self) -> bool {
        matches!(self.kind, 0x05 | 0x0f | 0x85)
    }
}

struct HashingReader<'dev, D> {
    device: &'dev mut D,
    sector_bytes: u64,
    hasher: Sha256,
}

impl<D: Read + Seek> HashingReader<'_, D> {
    fn read(&mut self, lba: u64, bytes: u64) -> io::Result<Vec<u8>> {
        let length = usize::try_from(bytes).map_err(io::Error::other)?;
        let offset = lba.checked_mul(self.sector_bytes).ok_or_else(beyond_disk)?;
        let mut buffer = vec![0; length];
        self.device.seek(SeekFrom::Start(offset))?;
        self.device.read_exact(&mut buffer)?;
        self.hasher.update(lba.to_le_bytes());
        self.hasher.update(&buffer);
        Ok(buffer)
    }
}

fn beyond_disk() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "a read past the end of the disk",
    )
}

pub fn read_table<D: Read + Seek>(
    device: &mut D,
    sector_bytes: u64,
    disk_bytes: u64,
) -> io::Result<PartitionTable> {
    if !units::is_supported_sector(sector_bytes) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "impossible sector size",
        ));
    }
    let total_sectors = disk_bytes / sector_bytes;
    if total_sectors * sector_bytes < 2 * EDGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "too small to hold a table",
        ));
    }
    let last_lba = total_sectors - 1;
    let mut reader = HashingReader {
        device,
        sector_bytes,
        hasher: Sha256::new(),
    };
    let edge_sectors = EDGE_BYTES / sector_bytes;
    let start_edge = reader.read(0, EDGE_BYTES)?;
    reader.read(total_sectors - edge_sectors, EDGE_BYTES)?;
    let kind = table_kind(&mut reader, &start_edge, last_lba)?;
    Ok(PartitionTable {
        kind,
        sha256: reader.hasher.finalize().into(),
    })
}

fn table_kind<D: Read + Seek>(
    reader: &mut HashingReader<'_, D>,
    start_edge: &[u8],
    last_lba: u64,
) -> io::Result<TableKind> {
    let sector = usize::try_from(reader.sector_bytes).map_err(io::Error::other)?;
    let Some(slots) = mbr_slots(&start_edge[..sector]) else {
        return Ok(TableKind::Nothing);
    };
    if !slots.iter().any(|slot| slot.kind == PROTECTIVE_TYPE) {
        return Ok(if slots.is_empty() {
            TableKind::Nothing
        } else {
            TableKind::Mbr(slots)
        });
    }
    let hybrid_mbr = slots.len() > 1;
    let primary_sector = &start_edge[sector..2 * sector];
    let primary = gpt::parse_header(primary_sector, GptCopy::Primary, 1, last_lba);
    let backup_sector = reader.read(last_lba, reader.sector_bytes)?;
    let backup = gpt::parse_header(&backup_sector, GptCopy::Backup, last_lba, last_lba);
    let no_gpt_signature = [&primary, &backup].iter().all(|header| {
        matches!(
            header,
            Err(GptDamage::BadHeader {
                why: HeaderFault::Signature,
                ..
            })
        )
    });
    if no_gpt_signature {
        return Ok(TableKind::DamagedGpt(GptDamage::NoHeader));
    }
    let primary_entries = entries_of(reader, primary.as_ref(), GptCopy::Primary)?;
    let backup_entries = entries_of(reader, backup.as_ref(), GptCopy::Backup)?;
    let assembled = primary.and_then(|primary| {
        let backup = backup?;
        gpt::assemble(
            &primary,
            &backup,
            primary_entries?,
            &backup_entries?,
            hybrid_mbr,
        )
    });
    Ok(match assembled {
        Ok(gpt) => TableKind::Gpt(gpt),
        Err(damage) => TableKind::DamagedGpt(damage),
    })
}

fn entries_of<D: Read + Seek>(
    reader: &mut HashingReader<'_, D>,
    header: Result<&Header, &GptDamage>,
    copy: GptCopy,
) -> io::Result<Result<Vec<GptEntry>, GptDamage>> {
    let header = match header {
        Ok(header) => header,
        Err(damage) => return Ok(Err(damage.clone())),
    };
    let bytes = reader.read(header.entries_lba, header.entries_bytes())?;
    Ok(gpt::parse_entries(header, &bytes, copy))
}

fn mbr_slots(mbr: &[u8]) -> Option<Vec<MbrEntry>> {
    if mbr[510..512] != MBR_SIGNATURE {
        return None;
    }
    let raw_slots =
        mbr[MBR_ENTRIES_AT..MBR_ENTRIES_AT + 4 * MBR_ENTRY_BYTES].chunks_exact(MBR_ENTRY_BYTES);
    let mut used = Vec::new();
    for (slot, number) in raw_slots.zip(1..) {
        if !BOOT_FLAGS.contains(&slot[MBR_BOOT_FLAG_OFFSET]) {
            return None;
        }
        let entry = MbrEntry {
            number,
            kind: slot[MBR_TYPE_OFFSET],
            first_lba: u64::from(le_u32(slot, MBR_START_OFFSET)),
            sectors: u64::from(le_u32(slot, MBR_SECTORS_OFFSET)),
        };
        if entry.sectors != 0 {
            used.push(entry);
        }
    }
    Some(used)
}
