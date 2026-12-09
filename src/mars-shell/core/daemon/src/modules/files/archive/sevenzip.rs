use std::fs;
use std::io::Read;
use std::path::Path;

mod extraction;
mod listing;
mod progress;
mod running;

pub(super) use extraction::extracted;
pub(super) use listing::listed;

const SIGNATURE: &[u8] = b"7z\xBC\xAF\x27\x1C";
const WORK_FOLDER: &str = ".unpacking";

#[must_use]
pub(super) fn is_seven_zip(archive: &Path) -> bool {
    let mut start = [0_u8; SIGNATURE.len()];
    fs::File::open(archive)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == SIGNATURE)
}

#[cfg(test)]
mod tests;
