use std::fs;
use std::os::unix::fs as unix_fs;
use std::path::Path;
use std::time::Duration;

use resvg::tiny_skia::Pixmap;

use super::build_error::BuildError;
use super::ready_made::MAX_THEME_BYTES;
use super::render::{rendered, resized};
use super::shape::{Look, Shape};
use super::spot::Spot;
use super::xcursor::{CursorImage, MAX_SHAPE_BYTES, MAX_SIDE, read_xcursor, write_xcursor};

const SCALES: [u32; 2] = [1, 2];
const CURSORS_FOLDER: &str = "cursors";
const INDEX_THEME: &str = "index.theme";
const PIXEL_BYTES: u64 = 4;

pub(super) fn write_index_theme(name: &str, theme: &Path) -> Result<(), BuildError> {
    let path = theme.join(INDEX_THEME);
    fs::write(&path, format!("[Icon Theme]\nName={name}\n"))
        .map_err(BuildError::io("writing", &path))
}

pub(super) fn write_cursors(shapes: &[Shape], size: u32, theme: &Path) -> Result<(), BuildError> {
    let folder = theme.join(CURSORS_FOLDER);
    fs::create_dir(&folder).map_err(BuildError::io("creating", &folder))?;
    let mut remaining = MAX_THEME_BYTES;
    for shape in shapes {
        if matches!(shape.look, Look::Bitmaps) {
            let bytes: u64 = SCALES
                .iter()
                .map(|scale| bitmap_bytes(shape, size * scale))
                .sum::<Result<_, _>>()?;
            if bytes > MAX_SHAPE_BYTES || bytes > remaining {
                return Err(BuildError::TooLarge);
            }
            remaining -= bytes;
        }
        let images: Vec<CursorImage> = SCALES
            .iter()
            .flat_map(|scale| images_at(shape, size * scale))
            .collect();
        write_xcursor(&folder.join(&shape.ready.name), &images)?;
        for alias in &shape.ready.aliases {
            let link = folder.join(alias);
            unix_fs::symlink(&shape.ready.name, &link).map_err(BuildError::io("linking", &link))?;
        }
    }
    Ok(())
}

fn bitmap_bytes(shape: &Shape, nominal: u32) -> Result<u64, BuildError> {
    shape
        .ready
        .bitmaps_nearest(nominal)
        .expect("a shape shown with bitmaps has ready-made images")
        .iter()
        .map(|image| {
            let [width, height] = dimensions(image, nominal);
            if width > MAX_SIDE || height > MAX_SIDE {
                return Err(BuildError::TooLarge);
            }
            Ok(u64::from(width) * u64::from(height) * PIXEL_BYTES)
        })
        .sum()
}

#[must_use]
pub(in crate::modules::pointer) fn drawn_size(theme: &Path) -> Option<u32> {
    let first = fs::read_dir(theme.join(CURSORS_FOLDER))
        .ok()?
        .filter_map(Result::ok)
        .find(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))?;
    read_xcursor(&first.path())
        .ok()?
        .iter()
        .map(|image| image.nominal)
        .min()
}

fn images_at(shape: &Shape, nominal: u32) -> Vec<CursorImage> {
    let spot = shape.ready.spot;
    match &shape.look {
        Look::Drawn(frames) => frames
            .iter()
            .zip(&shape.ready.delays)
            .map(|(frame, delay)| {
                placed(
                    rendered(&frame.tree, nominal, nominal),
                    nominal,
                    spot,
                    *delay,
                )
            })
            .collect(),
        Look::Bitmaps => shape
            .ready
            .bitmaps_nearest(nominal)
            .expect("a shape shown with bitmaps has ready-made images")
            .iter()
            .map(|image| {
                let [width, height] = dimensions(image, nominal);
                placed(
                    resized(&image.pixels, width, height),
                    nominal,
                    spot,
                    image.delay,
                )
            })
            .collect(),
    }
}

fn dimensions(image: &CursorImage, nominal: u32) -> [u32; 2] {
    [image.width(), image.height()].map(|side| rescaled(side, image.nominal, nominal))
}

fn placed(pixels: Pixmap, nominal: u32, spot: Spot, delay: Duration) -> CursorImage {
    let spot = spot.in_pixels(pixels.width(), pixels.height());
    CursorImage {
        nominal,
        pixels,
        spot,
        delay,
    }
}

fn rescaled(side: u32, from_nominal: u32, to_nominal: u32) -> u32 {
    let from_nominal = u64::from(from_nominal.max(1));
    let side = (u64::from(side) * u64::from(to_nominal) + from_nominal / 2) / from_nominal;
    u32::try_from(side.max(1))
        .expect("a side of at most 32767 px times a nominal size of at most 192 fits a u32")
}
