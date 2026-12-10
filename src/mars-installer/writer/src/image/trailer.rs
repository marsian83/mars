// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::os::unix::fs::FileExt;

use xxhash_rust::xxh64::xxh64;

use super::ImageError;
use super::Layout;
use crate::aligned::DIRECT_IO_ALIGN;

const SEAL_MAGIC: u64 = u64::from_le_bytes(*b"MARSSUM1");
const SUM_BYTES: usize = 8;
const SUM_SEED: u64 = 0;

pub(crate) fn block_sum(bytes: &[u8]) -> u64 {
    xxh64(bytes, SUM_SEED)
}

pub(crate) fn is_sealed(image: &File, image_bytes: u64) -> Result<bool, ImageError> {
    let Some(magic_at) = image_bytes.checked_sub(SUM_BYTES as u64) else {
        return Ok(false);
    };
    let mut magic = [0; SUM_BYTES];
    image
        .read_exact_at(&mut magic, magic_at)
        .map_err(ImageError::Read)?;
    Ok(u64::from_le_bytes(magic) == SEAL_MAGIC)
}

pub(super) fn read_sums(
    image: &File,
    image_bytes: u64,
    layout: &Layout,
) -> Result<Vec<u64>, ImageError> {
    if !is_sealed(image, image_bytes)? {
        return Err(ImageError::Unsealed);
    }
    let sums_bytes = layout.frames.len() * SUM_BYTES;
    let trailer_bytes = (sums_bytes + SUM_BYTES) as u64;
    if image_bytes - layout.squashfs_bytes < trailer_bytes {
        return Err(ImageError::Unsealed);
    }
    let mut sums = vec![0; sums_bytes];
    image
        .read_exact_at(&mut sums, image_bytes - trailer_bytes)
        .map_err(ImageError::Read)?;
    Ok(sums
        .chunks_exact(SUM_BYTES)
        .map(|sum| u64::from_le_bytes(sum.try_into().expect("chunks_exact gives whole sums")))
        .collect())
}

pub(crate) fn trailer_for(image_bytes: u64, sums: &[u64]) -> Vec<u8> {
    let sums_end = image_bytes + ((sums.len() + 1) * SUM_BYTES) as u64;
    let padding = sums_end.next_multiple_of(DIRECT_IO_ALIGN as u64) - sums_end;
    let mut trailer = vec![0; usize::try_from(padding).expect("padding is under one sector")];
    for sum in sums {
        trailer.extend_from_slice(&sum.to_le_bytes());
    }
    trailer.extend_from_slice(&SEAL_MAGIC.to_le_bytes());
    trailer
}
