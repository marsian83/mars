use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use crate::aligned::AlignedBuffer;
use crate::image::block_sum;
use crate::progress::Progress;
use crate::progress::ProgressReport;
use crate::write::Written;

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("reading back byte {offset} of the target: {source}")]
    Read { offset: u64, source: io::Error },
    #[error("the target differs from the image in the block at byte {offset}")]
    Differs { offset: u64 },
    #[error("the read-back was cancelled")]
    Cancelled,
}

pub fn verify(
    target: OwnedFd,
    written: &Written,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<(), VerifyError> {
    let target = File::from(target);
    let mut report = ProgressReport::new(written.filesystem_bytes(), on_progress);
    let mut buffer = AlignedBuffer::zeroed(written.largest_frame_bytes());
    for frame in written.frames() {
        if cancel.load(Ordering::Relaxed) {
            return Err(VerifyError::Cancelled);
        }
        let read_back = buffer.first_mut(frame.length);
        target
            .read_exact_at(read_back, frame.offset)
            .map_err(|source| VerifyError::Read {
                offset: frame.offset,
                source,
            })?;
        if block_sum(read_back) != frame.sum {
            return Err(VerifyError::Differs {
                offset: frame.offset,
            });
        }
        report.advance(frame.length as u64);
    }
    report.finish();
    Ok(())
}
