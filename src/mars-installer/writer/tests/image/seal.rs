// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::process::Command;

use mars_image_writer::ImageError;
use mars_image_writer::SealError;
use mars_image_writer::SealedImage;
use xxhash_rust::xxh64::xxh64;

use crate::common::mixed_raw;
use crate::common::raw_file;
use crate::common::scratch;
use crate::common::unsealed;

const SECTOR: u64 = 4096;
const SUM_BYTES: u64 = 8;

#[test]
fn a_sealed_image_is_still_a_squashfs_of_the_raw_image() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = unsealed(dir.path(), &raw);
    mars_image_writer::seal_squashfs(&image).unwrap();
    let unpacked = dir.path().join("unpacked");

    let status = Command::new("/usr/bin/unsquashfs")
        .args(["-quiet", "-no-progress", "-dest"])
        .arg(&unpacked)
        .arg(&image)
        .status()
        .unwrap();

    assert!(status.success());
    assert_eq!(fs::read(unpacked.join("root.img")).unwrap(), raw);
}

#[test]
fn sealing_changes_only_the_end_and_ends_on_a_whole_sector() {
    let dir = scratch();
    let image = unsealed(dir.path(), &mixed_raw());
    let before = fs::read(&image).unwrap();

    mars_image_writer::seal_squashfs(&image).unwrap();

    let after = fs::read(&image).unwrap();
    assert!(after.starts_with(&before));
    assert!((after.len() as u64).is_multiple_of(SECTOR));
    assert_eq!(after[after.len() - 8..], *b"MARSSUM1");
}

#[test]
fn a_blocks_seal_is_the_xxh64_of_its_stored_bytes() {
    let dir = scratch();
    let image = unsealed(dir.path(), &mixed_raw());
    mars_image_writer::seal_squashfs(&image).unwrap();
    let sealed = SealedImage::open(&image).unwrap();
    let frames = sealed.frames();
    let file = File::open(&image).unwrap();
    let image_bytes = file.metadata().unwrap().len();

    for frame in frames {
        let mut stored = vec![0; frame.source_bytes];
        file.read_exact_at(&mut stored, frame.source_offset)
            .unwrap();
        let mut sum = [0; 8];
        let sum_at = image_bytes - SUM_BYTES * (frames.len() - frame.index + 1) as u64;
        file.read_exact_at(&mut sum, sum_at).unwrap();
        assert_eq!(
            u64::from_le_bytes(sum),
            xxh64(&stored, 0),
            "block {}",
            frame.index
        );
    }
}

#[test]
fn sealing_twice_is_refused_and_changes_nothing() {
    let dir = scratch();
    let image = unsealed(dir.path(), &mixed_raw());
    mars_image_writer::seal_squashfs(&image).unwrap();
    let before = fs::read(&image).unwrap();

    let outcome = mars_image_writer::seal_squashfs(&image);

    assert!(matches!(outcome, Err(SealError::AlreadySealed(_))));
    assert_eq!(fs::read(&image).unwrap(), before);
}

#[test]
fn sealing_what_is_not_a_squashfs_is_refused() {
    let dir = scratch();
    let raw = raw_file(dir.path(), &mixed_raw());

    let outcome = mars_image_writer::seal_squashfs(&raw);

    assert!(matches!(
        outcome,
        Err(SealError::Image(ImageError::NotSquashfs))
    ));
}
