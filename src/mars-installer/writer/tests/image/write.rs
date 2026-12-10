// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs;
use std::sync::atomic::AtomicBool;

use mars_image_writer::Progress;
use mars_image_writer::VerifyError;

use crate::common::BLOCK;
use crate::common::OLD_DATA;
use crate::common::filled_target;
use crate::common::flip_byte;
use crate::common::mixed_raw;
use crate::common::random_raw;
use crate::common::scratch;
use crate::common::sealed;
use crate::common::write_image;
use crate::common::write_watching;
use crate::common::zero_frame_range;

#[test]
fn the_written_target_is_the_raw_image() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());

    let written = write_image(&image, &target).unwrap();

    assert_eq!(written.filesystem_bytes(), raw.len() as u64);
    assert_eq!(fs::read(&target).unwrap(), raw);
}

#[test]
fn an_image_without_zero_blocks_is_written_too() {
    let dir = scratch();
    let raw = random_raw(3);
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());

    write_image(&image, &target).unwrap();

    assert_eq!(fs::read(&target).unwrap(), raw);
}

#[test]
fn zero_blocks_are_written_over_old_data() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());

    write_image(&image, &target).unwrap();

    let (start, end) = zero_frame_range();
    let written = fs::read(&target).unwrap();
    assert!(written[start..end].iter().all(|byte| *byte == 0));
}

#[test]
fn a_bigger_target_gets_the_image_at_its_start_and_keeps_the_rest() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len() + BLOCK);

    write_image(&image, &target).unwrap();

    let written = fs::read(&target).unwrap();
    assert_eq!(written[..raw.len()], raw[..]);
    assert!(written[raw.len()..].iter().all(|byte| *byte == OLD_DATA));
}

#[test]
fn progress_climbs_to_the_whole_image() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());
    let mut seen: Vec<Progress> = Vec::new();

    write_watching(&image, &target, &AtomicBool::new(false), &mut |progress| {
        seen.push(progress);
    })
    .unwrap();

    let total = raw.len() as u64;
    assert!(
        seen.windows(2)
            .all(|pair| pair[0].done_bytes <= pair[1].done_bytes)
    );
    assert!(seen.iter().all(|progress| progress.total_bytes == total));
    assert_eq!(seen.last().unwrap().done_bytes, total);
}

#[test]
fn repeated_writes_of_many_blocks_are_identical() {
    let dir = scratch();
    let raw = random_raw(64);
    let image = sealed(dir.path(), &raw);

    for _ in 0..3 {
        let target = filled_target(dir.path(), raw.len());
        write_image(&image, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), raw);
    }
}

#[test]
fn the_read_back_passes_on_a_good_write() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());
    let written = write_image(&image, &target).unwrap();
    let mut last = None;

    let reading = mars_image_writer::open_target_for_reading(&target).unwrap();
    mars_image_writer::verify(
        reading,
        &written,
        &AtomicBool::new(false),
        &mut |progress| {
            last = Some(progress);
        },
    )
    .unwrap();

    assert_eq!(last.unwrap().done_bytes, raw.len() as u64);
}

#[test]
fn the_read_back_names_the_block_that_changed() {
    let dir = scratch();
    let raw = mixed_raw();
    let image = sealed(dir.path(), &raw);
    let target = filled_target(dir.path(), raw.len());
    let written = write_image(&image, &target).unwrap();
    let changed_block = 6 * BLOCK as u64;
    flip_byte(&target, changed_block + 100);

    let reading = mars_image_writer::open_target_for_reading(&target).unwrap();
    let outcome =
        mars_image_writer::verify(reading, &written, &AtomicBool::new(false), &mut |_| {});

    assert!(matches!(
        outcome,
        Err(VerifyError::Differs { offset }) if offset == changed_block
    ));
}
