use std::fs::File;
use std::path::Path;

use super::Frame;
use super::ImageError;
use super::read_layout;
use super::trailer::read_sums;

pub struct SealedImage {
    file: File,
    frames: Vec<Frame>,
    sums: Vec<u64>,
    filesystem_bytes: u64,
}

impl SealedImage {
    pub fn open(path: &Path) -> Result<Self, ImageError> {
        let file = File::open(path).map_err(ImageError::Read)?;
        let image_bytes = file.metadata().map_err(ImageError::Read)?.len();
        let layout = read_layout(&file, image_bytes)?;
        let sums = read_sums(&file, image_bytes, &layout)?;
        Ok(Self {
            file,
            frames: layout.frames,
            sums,
            filesystem_bytes: layout.filesystem_bytes,
        })
    }

    #[must_use]
    pub fn filesystem_bytes(&self) -> u64 {
        self.filesystem_bytes
    }

    #[must_use]
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    pub(crate) fn sealed_sum(&self, frame: &Frame) -> u64 {
        self.sums[frame.index]
    }

    pub(crate) fn largest_frame_bytes(&self) -> usize {
        self.frames
            .iter()
            .map(|frame| frame.target_bytes)
            .max()
            .expect("a sealed image has at least one frame")
    }

    pub(crate) fn file(&self) -> &File {
        &self.file
    }
}
