use std::io;

use crate::image::ImageError;

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("reading the target's size: {0}")]
    TargetUnusable(#[source] io::Error),
    #[error("the target is {target_bytes} bytes, smaller than the {image_bytes}-byte image")]
    TargetTooSmall { target_bytes: u64, image_bytes: u64 },
    #[error("starting the writer's threads: {0}")]
    Resources(#[source] io::Error),
    #[error("reading block {frame} at byte {offset} of the image: {source}")]
    MediumRead {
        frame: usize,
        offset: u64,
        source: io::Error,
    },
    #[error("block {frame} at byte {offset} of the image does not match its seal")]
    BlockDamaged { frame: usize, offset: u64 },
    #[error("block {frame} of the image does not decode to one whole block")]
    BlockUndecodable { frame: usize },
    #[error("writing at byte {offset} of the target: {source}")]
    TargetWrite { offset: u64, source: io::Error },
    #[error("flushing the target: {0}")]
    Sync(#[source] io::Error),
    #[error("the write was cancelled")]
    Cancelled,
}

impl WriteError {
    #[must_use]
    pub fn touched_target(&self) -> bool {
        match self {
            Self::Image(_) | Self::TargetUnusable(_) | Self::TargetTooSmall { .. } => false,
            Self::Resources(_)
            | Self::MediumRead { .. }
            | Self::BlockDamaged { .. }
            | Self::BlockUndecodable { .. }
            | Self::TargetWrite { .. }
            | Self::Sync(_)
            | Self::Cancelled => true,
        }
    }
}
