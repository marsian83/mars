// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::Path;

use mars_image_writer::Encoding;
use mars_image_writer::SealedImage;

use crate::common::BLOCK;
use crate::common::Random;
use crate::common::scratch;
use crate::common::sealed;

const RUNS: usize = 600;
const SUPERBLOCK_BYTES: usize = 96;
const INODE_TABLE_FIELD: usize = 64;
const ALIGN: usize = 4096;
const INTERESTING: [u64; 15] = [
    0,
    1,
    2,
    95,
    96,
    4095,
    4096,
    8192,
    1 << 24,
    (1 << 24) + 1,
    0x7fff_ffff,
    0xffff_ffff,
    0x7fff_ffff_ffff_ffff,
    u64::MAX,
    u64::MAX - 4095,
];

fn small_mixed_raw() -> Vec<u8> {
    let mut random = Random::seeded(3);
    let mut raw = random.bytes(BLOCK);
    raw.extend(vec![0; BLOCK]);
    raw.extend(b"mars ".iter().copied().cycle().take(4 * ALIGN));
    raw
}

fn small_random_raw() -> Vec<u8> {
    Random::seeded(4).bytes(BLOCK + ALIGN)
}

fn mutated(original: &[u8], random: &mut Random) -> Vec<u8> {
    let mut data = original.to_vec();
    let inode_table = u64::from_le_bytes(
        data[INODE_TABLE_FIELD..INODE_TABLE_FIELD + 8]
            .try_into()
            .unwrap(),
    );
    for _ in 0..=random.below(4) {
        let width = 1_usize << random.below(4);
        let at = match random.below(4) {
            0 => random.below(SUPERBLOCK_BYTES as u64),
            1 if inode_table < data.len() as u64 => {
                inode_table + random.below(data.len() as u64 - inode_table)
            }
            _ => random.below(data.len() as u64),
        };
        let at = usize::try_from(at).unwrap();
        if at + width > data.len() {
            continue;
        }
        let value = match random.below(3) {
            0 => random.next_u64(),
            1 => (data.len() as u64)
                .wrapping_add(random.below(9))
                .wrapping_sub(4),
            _ => INTERESTING[usize::try_from(random.below(INTERESTING.len() as u64)).unwrap()],
        };
        data[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    if random.below(8) == 0 {
        let kept =
            SUPERBLOCK_BYTES as u64 + random.below((data.len() - SUPERBLOCK_BYTES) as u64 + 1);
        data.truncate(usize::try_from(kept).unwrap());
    }
    data
}

fn assert_placed_inside(image: &SealedImage, file_bytes: u64) {
    let mut target_offset = 0;
    assert!(!image.frames().is_empty());
    for (index, frame) in image.frames().iter().enumerate() {
        assert_eq!(frame.index, index);
        assert!(frame.source_offset + frame.source_bytes as u64 <= file_bytes);
        assert_eq!(frame.target_offset, target_offset);
        assert!(frame.target_bytes > 0 && frame.target_bytes.is_multiple_of(ALIGN));
        match frame.encoding {
            Encoding::Stored => assert_eq!(frame.source_bytes, frame.target_bytes),
            Encoding::Sparse => assert_eq!(frame.source_bytes, 0),
            Encoding::Compressed => assert!(frame.source_bytes > 0),
        }
        target_offset += frame.target_bytes as u64;
    }
    assert_eq!(target_offset, image.filesystem_bytes());
}

fn sealed_bytes(dir: &Path, raw: &[u8]) -> Vec<u8> {
    let image = sealed(dir, raw);
    let bytes = fs::read(&image).unwrap();
    assert!(SealedImage::open(&image).is_ok());
    bytes
}

#[test]
fn mutated_images_are_refused_or_placed_inside_the_file() {
    let dir = scratch();
    let originals = [
        sealed_bytes(dir.path(), &small_mixed_raw()),
        sealed_bytes(dir.path(), &small_random_raw()),
    ];
    let candidate = dir.path().join("candidate.sfs");
    let mut random = Random::seeded(0x9e37_79b9_7f4a_7c15);
    let (mut placed, mut refused) = (0, 0);

    for run in 0..RUNS {
        let data = mutated(&originals[run % originals.len()], &mut random);
        fs::write(&candidate, &data).unwrap();
        match SealedImage::open(&candidate) {
            Ok(image) => {
                assert_placed_inside(&image, data.len() as u64);
                placed += 1;
            }
            Err(_) => refused += 1,
        }
    }

    assert!(
        placed > 0 && refused > 0,
        "{placed} placed, {refused} refused"
    );
}
