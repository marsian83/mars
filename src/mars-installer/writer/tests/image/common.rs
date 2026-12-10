// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs;
use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use mars_image_writer::Progress;
use mars_image_writer::WriteError;
use mars_image_writer::Written;
use tempfile::TempDir;

pub(crate) const BLOCK: usize = 256 * 1024;
pub(crate) const OLD_DATA: u8 = 0xaa;
const TAIL: usize = 8192;

pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn seeded(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(crate) fn below(&mut self, bound: u64) -> u64 {
        self.next_u64() % bound
    }

    pub(crate) fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next_u64().to_le_bytes()[0]).collect()
    }
}

pub(crate) fn scratch() -> TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

pub(crate) fn mixed_raw() -> Vec<u8> {
    let mut random = Random::seeded(1);
    let mut raw = random.bytes(4 * BLOCK);
    raw.extend(vec![0; 2 * BLOCK]);
    raw.extend(b"mars ".iter().copied().cycle().take(4 * BLOCK));
    raw.extend(random.bytes(TAIL));
    raw
}

pub(crate) fn random_raw(blocks: usize) -> Vec<u8> {
    Random::seeded(2).bytes(blocks * BLOCK)
}

pub(crate) fn zero_frame_range() -> (usize, usize) {
    (4 * BLOCK, 6 * BLOCK)
}

pub(crate) fn raw_file(dir: &Path, raw: &[u8]) -> PathBuf {
    let path = dir.join("root.img");
    fs::write(&path, raw).unwrap();
    path
}

pub(crate) fn sealed(dir: &Path, raw: &[u8]) -> PathBuf {
    let image = dir.join("root.sfs");
    mars_image_writer::seal_raw_image(&raw_file(dir, raw), &image).unwrap();
    image
}

pub(crate) fn unsealed(dir: &Path, raw: &[u8]) -> PathBuf {
    let image = dir.join("unsealed.sfs");
    mars_image_writer::squash_raw_image(&raw_file(dir, raw), &image).unwrap();
    image
}

pub(crate) fn filled_target(dir: &Path, len: usize) -> PathBuf {
    let path = dir.join("target");
    fs::write(&path, vec![OLD_DATA; len]).unwrap();
    path
}

pub(crate) fn is_untouched(target: &Path) -> bool {
    fs::read(target)
        .unwrap()
        .iter()
        .all(|byte| *byte == OLD_DATA)
}

pub(crate) fn write_image(image: &Path, target: &Path) -> Result<Written, WriteError> {
    write_watching(image, target, &AtomicBool::new(false), &mut |_| {})
}

pub(crate) fn write_watching(
    image: &Path,
    target: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Written, WriteError> {
    let target = mars_image_writer::open_target_for_writing(target).unwrap();
    mars_image_writer::write(image, target, cancel, on_progress)
}

pub(crate) fn flip_byte(path: &Path, offset: u64) {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let mut byte = [0];
    file.read_exact_at(&mut byte, offset).unwrap();
    file.write_all_at(&[byte[0] ^ 1], offset).unwrap();
}

pub(crate) fn put_u64(path: &Path, offset: u64, value: u64) {
    let file = OpenOptions::new().write(true).open(path).unwrap();
    file.write_all_at(&value.to_le_bytes(), offset).unwrap();
}
