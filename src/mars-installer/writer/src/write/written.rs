#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub(crate) filesystem_bytes: u64,
    pub(crate) frames: Vec<WrittenFrame>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WrittenFrame {
    pub(crate) offset: u64,
    pub(crate) length: usize,
    pub(crate) sum: u64,
}

impl Written {
    #[must_use]
    pub fn filesystem_bytes(&self) -> u64 {
        self.filesystem_bytes
    }

    pub(crate) fn frames(&self) -> &[WrittenFrame] {
        &self.frames
    }

    pub(crate) fn largest_frame_bytes(&self) -> usize {
        self.frames
            .iter()
            .map(|frame| frame.length)
            .max()
            .expect("a written image has at least one frame")
    }
}
