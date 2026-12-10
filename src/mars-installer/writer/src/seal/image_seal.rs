// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::Command;

use super::SealError;
use super::tool::run_tool;
use crate::image::Frame;
use crate::image::ImageError;
use crate::image::block_sum;
use crate::image::is_sealed;
use crate::image::read_layout;
use crate::image::trailer_for;

const MKSQUASHFS: &str = "/usr/bin/mksquashfs";
const BLOCK_SIZE: &str = "256K";

pub fn seal_raw_image(raw: &Path, sealed: &Path) -> Result<(), SealError> {
    squash_raw_image(raw, sealed)?;
    seal_squashfs(sealed)
}

pub fn squash_raw_image(raw: &Path, squashfs: &Path) -> Result<(), SealError> {
    run_tool(
        MKSQUASHFS,
        Command::new(MKSQUASHFS)
            .arg(raw)
            .arg(squashfs)
            .args([
                "-noappend",
                "-no-xattrs",
                "-all-root",
                "-quiet",
                "-no-progress",
            ])
            .args(["-comp", "zstd", "-b", BLOCK_SIZE, "-no-fragments"]),
    )
}

pub fn seal_squashfs(squashfs: &Path) -> Result<(), SealError> {
    let image = OpenOptions::new()
        .read(true)
        .write(true)
        .open(squashfs)
        .map_err(ImageError::Read)?;
    let image_bytes = image.metadata().map_err(ImageError::Read)?.len();
    let layout = read_layout(&image, image_bytes)?;
    if is_sealed(&image, image_bytes)? {
        return Err(SealError::AlreadySealed(squashfs.to_owned()));
    }
    let sums = block_sums(&image, &layout.frames)?;
    let write_error = |source| SealError::Write {
        path: squashfs.to_owned(),
        source,
    };
    image
        .write_all_at(&trailer_for(image_bytes, &sums), image_bytes)
        .map_err(write_error)?;
    image.sync_all().map_err(write_error)
}

fn block_sums(image: &File, frames: &[Frame]) -> Result<Vec<u64>, ImageError> {
    let mut stored = Vec::new();
    frames
        .iter()
        .map(|frame| {
            stored.resize(frame.source_bytes, 0);
            image
                .read_exact_at(&mut stored, frame.source_offset)
                .map_err(ImageError::Read)?;
            Ok(block_sum(&stored))
        })
        .collect()
}
