mod error;
mod frame_writer;
mod pipeline;
mod written;

use std::fs::File;
use std::io::Seek;
use std::io::SeekFrom;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::atomic::AtomicBool;

pub use error::WriteError;
pub use written::Written;

use crate::image::SealedImage;
use crate::progress::Progress;
use crate::progress::ProgressReport;

pub fn write(
    image: &Path,
    target: OwnedFd,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Written, WriteError> {
    let sealed = SealedImage::open(image)?;
    let mut target = File::from(target);
    let target_bytes = target
        .seek(SeekFrom::End(0))
        .map_err(WriteError::TargetUnusable)?;
    let image_bytes = sealed.filesystem_bytes();
    if target_bytes < image_bytes {
        return Err(WriteError::TargetTooSmall {
            target_bytes,
            image_bytes,
        });
    }
    let mut report = ProgressReport::new(image_bytes, on_progress);
    let frames = pipeline::write_frames(&sealed, &target, cancel, &mut report)?;
    target.sync_all().map_err(WriteError::Sync)?;
    report.finish();
    Ok(Written {
        filesystem_bytes: image_bytes,
        frames,
    })
}
