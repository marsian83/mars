// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use mars_image_writer::Encoding;
use mars_image_writer::Frame;
use mars_image_writer::ImageError;
use mars_image_writer::SealedImage;
use mars_image_writer::WriteError;
use mars_image_writer::Written;

use crate::common::BLOCK;
use crate::common::filled_target;
use crate::common::flip_byte;
use crate::common::is_untouched;
use crate::common::mixed_raw;
use crate::common::put_u64;
use crate::common::random_raw;
use crate::common::raw_file;
use crate::common::scratch;
use crate::common::sealed;
use crate::common::unsealed;
use crate::common::write_image;
use crate::common::write_watching;

const INODE_TABLE_FIELD: u64 = 64;
const DIRECTORY_TABLE_FIELD: u64 = 72;

fn refused_untouched(outcome: Result<Written, WriteError>, target: &Path) -> WriteError {
    let error = outcome.unwrap_err();
    assert!(!error.touched_target(), "{error}");
    assert!(is_untouched(target));
    error
}

fn mksquashfs(sources: &[&Path], squashfs: &Path, options: &[&str]) {
    let status = Command::new("/usr/bin/mksquashfs")
        .args(sources)
        .arg(squashfs)
        .args(["-noappend", "-no-xattrs", "-quiet", "-no-progress"])
        .args(options)
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn an_unsealed_squashfs_is_refused_untouched() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = unsealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());

    let error = refused_untouched(write_image(&image, &target), &target);

    assert!(matches!(error, WriteError::Image(ImageError::Unsealed)));
}

#[test]
fn a_truncated_image_is_refused_untouched() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let image_bytes = fs::metadata(&image).unwrap().len();
    OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap()
        .set_len(image_bytes - 4096)
        .unwrap();
    let target = filled_target(dir.path(), raw.len());

    let error = refused_untouched(write_image(&image, &target), &target);

    assert!(matches!(error, WriteError::Image(ImageError::Unsealed)));
}

#[test]
fn a_file_shorter_than_a_superblock_is_refused_untouched() {
    let dir = scratch();
    let image = dir.path().join("tiny.sfs");
    fs::write(&image, b"tiny").unwrap();
    let target = filled_target(dir.path(), BLOCK);

    let error = refused_untouched(write_image(&image, &target), &target);

    assert!(matches!(error, WriteError::Image(ImageError::NotSquashfs)));
}

#[test]
fn a_file_that_is_not_a_squashfs_is_refused_untouched() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = raw_file(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());

    let error = refused_untouched(write_image(&image, &target), &target);

    assert!(matches!(error, WriteError::Image(ImageError::NotSquashfs)));
}

#[test]
fn a_missing_image_is_refused_untouched() {
    let dir = scratch();
    let target = filled_target(dir.path(), BLOCK);

    let error = refused_untouched(
        write_image(&dir.path().join("missing.sfs"), &target),
        &target,
    );

    assert!(matches!(error, WriteError::Image(ImageError::Read(_))));
}

#[test]
fn squashfs_shapes_the_writer_does_not_take_are_refused_untouched() {
    let dir = scratch();
    let raw = raw_file(dir.path(), &mixed_raw());
    let other = dir.path().join("other.img");
    fs::copy(&raw, &other).unwrap();
    let target = filled_target(dir.path(), 16 * BLOCK);
    let cases: [(&str, Vec<&Path>, &[&str]); 3] = [
        (
            "fragment.sfs",
            vec![raw.as_path()],
            &["-comp", "zstd", "-b", "256K", "-always-use-fragments"],
        ),
        (
            "gzip.sfs",
            vec![raw.as_path()],
            &["-comp", "gzip", "-b", "256K", "-no-fragments"],
        ),
        (
            "two.sfs",
            vec![raw.as_path(), other.as_path()],
            &["-comp", "zstd", "-b", "256K", "-no-fragments"],
        ),
    ];

    let errors: Vec<WriteError> = cases
        .iter()
        .map(|(name, sources, options)| {
            let image = dir.path().join(name);
            mksquashfs(sources, &image, options);
            refused_untouched(write_image(&image, &target), &target)
        })
        .collect();

    assert!(matches!(
        errors[0],
        WriteError::Image(ImageError::EndsInFragment)
    ));
    assert!(matches!(
        errors[1],
        WriteError::Image(ImageError::NotZstd { .. })
    ));
    assert!(matches!(
        errors[2],
        WriteError::Image(ImageError::NotOneFile { inodes: 3 })
    ));
}

#[test]
fn a_one_byte_inode_table_is_refused_untouched() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let mut inode_table = [0; 8];
    File::open(&image)
        .unwrap()
        .read_exact_at(&mut inode_table, INODE_TABLE_FIELD)
        .unwrap();
    put_u64(
        &image,
        DIRECTORY_TABLE_FIELD,
        u64::from_le_bytes(inode_table) + 1,
    );
    let target = filled_target(dir.path(), raw.len());

    let error = refused_untouched(write_image(&image, &target), &target);

    assert!(matches!(
        error,
        WriteError::Image(ImageError::BadInodeTable)
    ));
}

#[test]
fn a_target_smaller_than_the_image_is_refused_untouched() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len() - 4096);

    let error = refused_untouched(write_image(&image, &target), &target);

    assert!(matches!(error, WriteError::TargetTooSmall { .. }));
}

#[test]
fn a_flipped_bit_in_a_stored_block_fails_the_write_and_names_it() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let stored = first_frame_encoded(&image, Encoding::Stored);
    flip_byte(&image, stored.source_offset + 1000);
    let target = filled_target(dir.path(), raw.len());

    let error = write_image(&image, &target).unwrap_err();

    assert!(matches!(error, WriteError::BlockDamaged { frame, .. } if frame == stored.index));
}

#[test]
fn a_flipped_bit_in_a_compressed_block_fails_the_write_and_names_it() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let compressed = first_frame_encoded(&image, Encoding::Compressed);
    flip_byte(
        &image,
        compressed.source_offset + compressed.source_bytes as u64 / 2,
    );
    let target = filled_target(dir.path(), raw.len());

    let error = write_image(&image, &target).unwrap_err();

    assert!(matches!(error, WriteError::BlockDamaged { frame, .. } if frame == compressed.index));
}

#[test]
fn a_damaged_seal_fails_the_write() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let frame_count = SealedImage::open(&image).unwrap().frames().len() as u64;
    let image_bytes = fs::metadata(&image).unwrap().len();
    flip_byte(&image, image_bytes - 8 - frame_count * 8);
    let target = filled_target(dir.path(), raw.len());

    let error = write_image(&image, &target).unwrap_err();

    assert!(matches!(error, WriteError::BlockDamaged { frame: 0, .. }));
}

#[test]
fn a_block_that_was_bad_before_sealing_fails_to_decode() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = unsealed(dir.path(), &raw);
    let layout_copy = dir.path().join("layout.sfs");
    fs::copy(&image, &layout_copy).unwrap();
    mars_image_writer::seal_squashfs(&layout_copy).unwrap();
    let compressed = first_frame_encoded(&layout_copy, Encoding::Compressed);
    let file = OpenOptions::new().write(true).open(&image).unwrap();
    file.write_all_at(&[0; 4], compressed.source_offset)
        .unwrap();
    mars_image_writer::seal_squashfs(&image).unwrap();
    let target = filled_target(dir.path(), raw.len());

    let error = write_image(&image, &target).unwrap_err();

    assert!(matches!(error, WriteError::BlockUndecodable { frame } if frame == compressed.index));
}

#[test]
fn a_target_that_refuses_writes_fails_with_the_offset() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());
    let read_only = OwnedFd::from(File::open(&target).unwrap());

    let error = mars_image_writer::write(&image, read_only, &AtomicBool::new(false), &mut |_| {})
        .unwrap_err();

    assert!(matches!(error, WriteError::TargetWrite { .. }));
    assert!(error.touched_target());
}

#[test]
fn a_cancel_mid_write_stops_it() {
    let dir = scratch();
    let raw = random_raw(64);
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());
    let cancel = AtomicBool::new(false);

    let error = write_watching(&image, &target, &cancel, &mut |_| {
        cancel.store(true, Ordering::Relaxed);
    })
    .unwrap_err();

    assert!(matches!(error, WriteError::Cancelled));
    assert!(error.touched_target());
}

#[test]
fn a_medium_that_vanishes_mid_write_fails_the_write() {
    let dir = scratch();
    let raw = random_raw(128);
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());
    let medium = OpenOptions::new().write(true).open(&image).unwrap();

    let error = write_watching(&image, &target, &AtomicBool::new(false), &mut |_| {
        medium.set_len(4096).unwrap();
    })
    .unwrap_err();

    assert!(matches!(error, WriteError::MediumRead { .. }), "{error}");
    assert!(error.touched_target());
}

fn first_frame_encoded(image: &Path, encoding: Encoding) -> Frame {
    *SealedImage::open(image)
        .unwrap()
        .frames()
        .iter()
        .find(|frame| frame.encoding == encoding)
        .unwrap()
}
