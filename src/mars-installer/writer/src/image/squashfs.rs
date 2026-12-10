// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::os::unix::fs::FileExt;

use zstd::bulk::Decompressor;

use super::Encoding;
use super::Frame;
use super::ImageError;
use super::little_endian::u16_at;
use super::little_endian::u32_at;
use super::little_endian::u64_at;
use crate::aligned::DIRECT_IO_ALIGN;

const MAGIC: u32 = 0x7371_7368;
const MAJOR_VERSION: u16 = 4;
const ZSTD: u16 = 6;
const FILE_AND_ROOT_DIRECTORY: u32 = 2;
const SUPERBLOCK_BYTES: usize = 96;
const METADATA_BLOCK_BYTES: usize = 8192;
const METADATA_STORED: u16 = 1 << 15;
const BLOCK_STORED: u32 = 1 << 24;
const NO_FRAGMENT: u32 = 0xffff_ffff;
const BASIC_FILE: u16 = 2;
const EXTENDED_FILE: u16 = 9;
const INODE_HEADER_BYTES: usize = 16;
const BASIC_FILE_BYTES: usize = 32;
const EXTENDED_FILE_BYTES: usize = 56;
const BLOCK_LIST_ENTRY_BYTES: usize = 4;
const SMALLEST_BLOCK_LOG: u16 = 12;
const LARGEST_BLOCK_LOG: u16 = 24;
const LARGEST_FRAME_BYTES: u64 = 1 << LARGEST_BLOCK_LOG;

pub(crate) struct Layout {
    pub(crate) frames: Vec<Frame>,
    pub(crate) squashfs_bytes: u64,
    pub(crate) filesystem_bytes: u64,
}

struct Superblock {
    inodes: u32,
    block_bytes: u32,
    block_log: u16,
    compressor: u16,
    major_version: u16,
    minor_version: u16,
    magic: u32,
    bytes_used: u64,
    inode_table: u64,
    directory_table: u64,
}

struct FileInode {
    blocks_start: u64,
    file_bytes: u64,
    fragment: u32,
    block_list_at: usize,
}

pub(crate) fn read_layout(image: &File, image_bytes: u64) -> Result<Layout, ImageError> {
    let superblock = read_superblock(image, image_bytes)?;
    let inodes = read_inode_table(image, &superblock)?;
    let file = first_file_inode(&inodes)?;
    let frames = frames_of(&superblock, &file, &inodes)?;
    Ok(Layout {
        frames,
        squashfs_bytes: superblock.bytes_used,
        filesystem_bytes: file.file_bytes,
    })
}

fn read_superblock(image: &File, image_bytes: u64) -> Result<Superblock, ImageError> {
    if image_bytes < SUPERBLOCK_BYTES as u64 {
        return Err(ImageError::NotSquashfs);
    }
    let mut bytes = [0; SUPERBLOCK_BYTES];
    image
        .read_exact_at(&mut bytes, 0)
        .map_err(ImageError::Read)?;
    let superblock = parse_superblock(&bytes).ok_or(ImageError::NotSquashfs)?;
    if superblock.magic != MAGIC
        || superblock.major_version != MAJOR_VERSION
        || superblock.minor_version != 0
    {
        return Err(ImageError::NotSquashfs);
    }
    if superblock.compressor != ZSTD {
        return Err(ImageError::NotZstd {
            compressor: superblock.compressor,
        });
    }
    if superblock.inodes != FILE_AND_ROOT_DIRECTORY {
        return Err(ImageError::NotOneFile {
            inodes: superblock.inodes,
        });
    }
    if !is_consistent(&superblock, image_bytes) {
        return Err(ImageError::BadSuperblock);
    }
    Ok(superblock)
}

fn parse_superblock(bytes: &[u8]) -> Option<Superblock> {
    Some(Superblock {
        magic: u32_at(bytes, 0)?,
        inodes: u32_at(bytes, 4)?,
        block_bytes: u32_at(bytes, 12)?,
        compressor: u16_at(bytes, 20)?,
        block_log: u16_at(bytes, 22)?,
        major_version: u16_at(bytes, 28)?,
        minor_version: u16_at(bytes, 30)?,
        bytes_used: u64_at(bytes, 40)?,
        inode_table: u64_at(bytes, 64)?,
        directory_table: u64_at(bytes, 72)?,
    })
}

fn is_consistent(superblock: &Superblock, image_bytes: u64) -> bool {
    let block_log_supported =
        (SMALLEST_BLOCK_LOG..=LARGEST_BLOCK_LOG).contains(&superblock.block_log);
    block_log_supported
        && superblock.block_bytes == 1 << superblock.block_log
        && superblock.bytes_used <= image_bytes
        && superblock.inode_table >= SUPERBLOCK_BYTES as u64
        && superblock.inode_table < superblock.directory_table
        && superblock.directory_table <= superblock.bytes_used
}

fn read_inode_table(image: &File, superblock: &Superblock) -> Result<Vec<u8>, ImageError> {
    let table_bytes = superblock.directory_table - superblock.inode_table;
    let table_bytes = usize::try_from(table_bytes).map_err(|_| ImageError::BadSuperblock)?;
    let mut table = vec![0; table_bytes];
    image
        .read_exact_at(&mut table, superblock.inode_table)
        .map_err(ImageError::Read)?;
    decode_metadata(&table)
}

fn decode_metadata(table: &[u8]) -> Result<Vec<u8>, ImageError> {
    let mut decompressor = Decompressor::new().map_err(ImageError::Read)?;
    let mut decoded = Vec::new();
    let mut block = [0; METADATA_BLOCK_BYTES];
    let mut position = 0;
    while position < table.len() {
        let header = u16_at(table, position).ok_or(ImageError::BadInodeTable)?;
        position += 2;
        let length = usize::from(header & !METADATA_STORED);
        let body = table
            .get(position..position + length)
            .filter(|_| length > 0 && length <= METADATA_BLOCK_BYTES)
            .ok_or(ImageError::BadInodeTable)?;
        if header & METADATA_STORED == 0 {
            let decoded_length = decompressor
                .decompress_to_buffer(body, &mut block[..])
                .map_err(|_| ImageError::BadInodeTable)?;
            decoded.extend_from_slice(&block[..decoded_length]);
        } else {
            decoded.extend_from_slice(body);
        }
        position += length;
    }
    Ok(decoded)
}

fn first_file_inode(inodes: &[u8]) -> Result<FileInode, ImageError> {
    let kind = u16_at(inodes, 0)
        .filter(|_| inodes.len() >= INODE_HEADER_BYTES)
        .ok_or(ImageError::EmptyInodeTable)?;
    let file = match kind {
        EXTENDED_FILE => extended_file(inodes),
        BASIC_FILE => basic_file(inodes),
        _ => return Err(ImageError::FirstInodeNotFile),
    };
    file.ok_or(ImageError::ShortInode)
}

fn extended_file(inode: &[u8]) -> Option<FileInode> {
    inode.get(..EXTENDED_FILE_BYTES)?;
    Some(FileInode {
        blocks_start: u64_at(inode, 16)?,
        file_bytes: u64_at(inode, 24)?,
        fragment: u32_at(inode, 44)?,
        block_list_at: EXTENDED_FILE_BYTES,
    })
}

fn basic_file(inode: &[u8]) -> Option<FileInode> {
    inode.get(..BASIC_FILE_BYTES)?;
    Some(FileInode {
        blocks_start: u64::from(u32_at(inode, 16)?),
        fragment: u32_at(inode, 20)?,
        file_bytes: u64::from(u32_at(inode, 28)?),
        block_list_at: BASIC_FILE_BYTES,
    })
}

fn frames_of(
    superblock: &Superblock,
    file: &FileInode,
    inodes: &[u8],
) -> Result<Vec<Frame>, ImageError> {
    if file.fragment != NO_FRAGMENT {
        return Err(ImageError::EndsInFragment);
    }
    let data_start = SUPERBLOCK_BYTES as u64;
    if !(data_start..=superblock.inode_table).contains(&file.blocks_start) {
        return Err(ImageError::BlocksOutsideData {
            offset: file.blocks_start,
        });
    }
    if file.file_bytes == 0 || !file.file_bytes.is_multiple_of(DIRECT_IO_ALIGN as u64) {
        return Err(ImageError::FileSizeUnaligned {
            bytes: file.file_bytes,
        });
    }
    let block_bytes = u64::from(superblock.block_bytes);
    let entries = block_list(file, inodes, file.file_bytes.div_ceil(block_bytes))?;
    let mut frames = Vec::with_capacity(entries.len() / BLOCK_LIST_ENTRY_BYTES);
    let mut source_offset = file.blocks_start;
    let mut target_offset = 0;
    for (index, entry) in entries.chunks_exact(BLOCK_LIST_ENTRY_BYTES).enumerate() {
        let entry = u32::from_le_bytes(entry.try_into().expect("chunks_exact gives whole entries"));
        let source_bytes = u64::from(entry & !BLOCK_STORED);
        let target_bytes = (file.file_bytes - target_offset).min(block_bytes);
        if source_bytes > LARGEST_FRAME_BYTES
            || source_bytes > superblock.inode_table - source_offset
        {
            return Err(ImageError::BadBlock { frame: index });
        }
        let encoding = if entry & BLOCK_STORED != 0 {
            if source_bytes != target_bytes {
                return Err(ImageError::StoredBlockWrongSize { frame: index });
            }
            Encoding::Stored
        } else if source_bytes == 0 {
            Encoding::Sparse
        } else {
            Encoding::Compressed
        };
        frames.push(Frame {
            index,
            encoding,
            source_offset,
            source_bytes: frame_len(source_bytes),
            target_offset,
            target_bytes: frame_len(target_bytes),
        });
        source_offset += source_bytes;
        target_offset += target_bytes;
    }
    Ok(frames)
}

fn block_list<'inodes>(
    file: &FileInode,
    inodes: &'inodes [u8],
    block_count: u64,
) -> Result<&'inodes [u8], ImageError> {
    usize::try_from(block_count)
        .ok()
        .and_then(|count| count.checked_mul(BLOCK_LIST_ENTRY_BYTES))
        .and_then(|bytes| bytes.checked_add(file.block_list_at))
        .and_then(|end| inodes.get(file.block_list_at..end))
        .ok_or(ImageError::BlockListTooLong)
}

fn frame_len(bytes: u64) -> usize {
    usize::try_from(bytes).expect("a frame is at most 16 MiB")
}
