// Copyright (c) 2026 Anton Hvornum
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

use zstd::bulk::Decompressor;

use super::WriteError;
use super::written::WrittenFrame;
use crate::aligned::AlignedBuffer;
use crate::image::Encoding;
use crate::image::Frame;
use crate::image::SealedImage;
use crate::image::block_sum;

pub(super) struct ReadFrame {
    pub(super) frame: Frame,
    pub(super) stored: Vec<u8>,
}

pub(super) struct FrameWriter {
    decompressor: Decompressor<'static>,
    decoded: AlignedBuffer,
}

impl FrameWriter {
    pub(super) fn new(image: &SealedImage) -> io::Result<Self> {
        Ok(Self {
            decompressor: Decompressor::new()?,
            decoded: AlignedBuffer::zeroed(image.largest_frame_bytes()),
        })
    }

    pub(super) fn write(
        &mut self,
        read: &ReadFrame,
        image: &SealedImage,
        target: &File,
    ) -> Result<WrittenFrame, WriteError> {
        let frame = read.frame;
        if block_sum(&read.stored) != image.sealed_sum(&frame) {
            return Err(WriteError::BlockDamaged {
                frame: frame.index,
                offset: frame.source_offset,
            });
        }
        let decoded = self.decoded.first_mut(frame.target_bytes);
        match frame.encoding {
            Encoding::Stored => decoded.copy_from_slice(&read.stored),
            Encoding::Sparse => decoded.fill(0),
            Encoding::Compressed => {
                let decoded_length = self
                    .decompressor
                    .decompress_to_buffer(&read.stored, decoded)
                    .map_err(|_| WriteError::BlockUndecodable { frame: frame.index })?;
                if decoded_length != frame.target_bytes {
                    return Err(WriteError::BlockUndecodable { frame: frame.index });
                }
            }
        }
        target
            .write_all_at(decoded, frame.target_offset)
            .map_err(|source| WriteError::TargetWrite {
                offset: frame.target_offset,
                source,
            })?;
        Ok(WrittenFrame {
            offset: frame.target_offset,
            length: frame.target_bytes,
            sum: block_sum(decoded),
        })
    }
}
