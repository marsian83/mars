use std::fs;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use resvg::tiny_skia::{IntSize, Pixmap};
use rustix::fs::OFlags;

use super::build_error::BuildError;
use super::spot::PixelSpot;

const MAGIC: &[u8; 4] = b"Xcur";
const FILE_HEADER_BYTES: u32 = 16;
const FILE_VERSION: u32 = 0x0001_0000;
const TOC_ENTRY_BYTES: u32 = 12;
const IMAGE_TYPE: u32 = 0xfffd_0002;
const IMAGE_HEADER_BYTES: u32 = 36;
const IMAGE_VERSION: u32 = 1;
pub(super) const MAX_SIDE: u32 = 0x7fff;
const WORD_BYTES: u32 = 4;
const MAX_CHUNKS: u32 = 4096;
pub(in crate::modules::pointer) const MAX_SHAPE_BYTES: u64 = 32 * 1024 * 1024;

pub(super) struct CursorImage {
    pub nominal: u32,
    pub pixels: Pixmap,
    pub spot: PixelSpot,
    pub delay: Duration,
}

impl CursorImage {
    #[must_use]
    pub(super) fn width(&self) -> u32 {
        self.pixels.width()
    }

    #[must_use]
    pub(super) fn height(&self) -> u32 {
        self.pixels.height()
    }
}

pub(super) fn sibling(path: &Path, folder: &Path) -> Result<PathBuf, BuildError> {
    let target = fs::canonicalize(path).map_err(BuildError::io("reading", path))?;
    if target.parent() != Some(folder) {
        return Err(BuildError::BadShapeName);
    }
    Ok(target)
}

pub(super) fn read_xcursor(path: &Path) -> Result<Vec<CursorImage>, BuildError> {
    let resolved;
    let source = if path.is_symlink() {
        let parent = path.parent().ok_or(BuildError::BadShapeName)?;
        let folder = fs::canonicalize(parent).map_err(BuildError::io("reading", parent))?;
        resolved = sibling(path, &folder)?;
        resolved.as_path()
    } else {
        path
    };
    let file = fs::File::options()
        .read(true)
        .custom_flags((OFlags::NONBLOCK | OFlags::NOFOLLOW).bits().cast_signed())
        .open(source)
        .map_err(BuildError::io("opening", path))?;
    let info = file.metadata().map_err(BuildError::io("reading", path))?;
    if !info.is_file() || info.len() > MAX_SHAPE_BYTES {
        return Err(BuildError::NotXcursor {
            path: path.to_path_buf(),
        });
    }
    let length = usize::try_from(info.len()).map_err(|_| BuildError::TooLarge)?;
    let mut bytes = Vec::with_capacity(length);
    file.take(MAX_SHAPE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(BuildError::io("reading", path))?;
    images_in(&bytes).ok_or_else(|| BuildError::NotXcursor {
        path: path.to_path_buf(),
    })
}

pub(in crate::modules::pointer) fn valid_xcursor(bytes: &[u8]) -> bool {
    images_in(bytes).is_some()
}

pub(super) fn write_xcursor(path: &Path, images: &[CursorImage]) -> Result<(), BuildError> {
    fs::write(path, encoded(images)).map_err(BuildError::io("writing", path))
}

fn word(bytes: &[u8], at: u32) -> Option<u32> {
    let start = usize::try_from(at).ok()?;
    let word: [u8; 4] = bytes.get(start..start + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(word))
}

fn images_in(bytes: &[u8]) -> Option<Vec<CursorImage>> {
    if bytes.len() as u64 > MAX_SHAPE_BYTES || bytes.get(..MAGIC.len())? != MAGIC {
        return None;
    }
    let header_bytes = word(bytes, WORD_BYTES)?;
    let entries = word(bytes, 3 * WORD_BYTES)?;
    if header_bytes < FILE_HEADER_BYTES || entries > MAX_CHUNKS {
        return None;
    }
    let table_end = header_bytes.checked_add(entries * TOC_ENTRY_BYTES)?;
    let mut remaining = bytes.len().checked_sub(usize::try_from(table_end).ok()?)?;
    let mut images = Vec::new();
    for index in 0..entries {
        let entry = header_bytes.checked_add(index.checked_mul(TOC_ENTRY_BYTES)?)?;
        if word(bytes, entry)? != IMAGE_TYPE {
            continue;
        }
        let position = word(bytes, entry.checked_add(2 * WORD_BYTES)?)?;
        if position < table_end {
            return None;
        }
        let image = image_at(bytes, position)?;
        if image.nominal == 0 || image.nominal != word(bytes, entry + WORD_BYTES)? {
            return None;
        }
        remaining = remaining.checked_sub(image.pixels.data().len())?;
        images.push(image);
    }
    (!images.is_empty()).then_some(images)
}

fn image_at(bytes: &[u8], position: u32) -> Option<CursorImage> {
    let field = |index: u32| word(bytes, position.checked_add(index * WORD_BYTES)?);
    let width = field(4)?;
    let height = field(5)?;
    if field(0)? < IMAGE_HEADER_BYTES
        || field(1)? != IMAGE_TYPE
        || !(1..=MAX_SIDE).contains(&width)
        || !(1..=MAX_SIDE).contains(&height)
        || field(6)? >= width
        || field(7)? >= height
    {
        return None;
    }
    let pixels_start = usize::try_from(position.checked_add(field(0)?)?).ok()?;
    let pixel_count = usize::try_from(width * height).ok()?;
    let argb = bytes.get(pixels_start..pixels_start + pixel_count * 4)?;
    let rgba: Vec<u8> = argb
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
        .collect();
    Some(CursorImage {
        nominal: field(2)?,
        pixels: Pixmap::from_vec(rgba, IntSize::from_wh(width, height)?)?,
        spot: PixelSpot {
            x: field(6)?,
            y: field(7)?,
        },
        delay: Duration::from_millis(u64::from(field(8)?)),
    })
}

fn encoded(images: &[CursorImage]) -> Vec<u8> {
    let count = u32::try_from(images.len()).expect("a pointer file holds a few dozen images");
    let chunks: Vec<Vec<u8>> = images.iter().map(image_chunk).collect();
    let mut words = vec![
        u32::from_le_bytes(*MAGIC),
        FILE_HEADER_BYTES,
        FILE_VERSION,
        count,
    ];
    let mut position = FILE_HEADER_BYTES + count * TOC_ENTRY_BYTES;
    for (image, chunk) in images.iter().zip(&chunks) {
        words.extend([IMAGE_TYPE, image.nominal, position]);
        position += u32::try_from(chunk.len()).expect("an image chunk is at most 4 GiB");
    }
    let mut file: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    for chunk in chunks {
        file.extend(chunk);
    }
    file
}

fn image_chunk(image: &CursorImage) -> Vec<u8> {
    let delay_ms = u32::try_from(image.delay.as_millis()).unwrap_or(u32::MAX);
    let header = [
        IMAGE_HEADER_BYTES,
        IMAGE_TYPE,
        image.nominal,
        IMAGE_VERSION,
        image.width(),
        image.height(),
        image.spot.x,
        image.spot.y,
        delay_ms,
    ];
    let mut chunk: Vec<u8> = header.into_iter().flat_map(u32::to_le_bytes).collect();
    for pixel in image.pixels.pixels() {
        chunk.extend([pixel.blue(), pixel.green(), pixel.red(), pixel.alpha()]);
    }
    chunk
}
