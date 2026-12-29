use thiserror::Error;

use super::resample::{self, Filter, Plane};

const RGB: usize = 3;
const GREY: usize = 1;
const LUMA_RED: u32 = 19595;
const LUMA_GREEN: u32 = 38470;
const LUMA_BLUE: u32 = 7471;
const LUMA_ROUNDING: u32 = 0x8000;
const LUMA_SHIFT: u32 = 16;

#[derive(Debug, Error)]
pub(super) enum PictureError {
    #[error("not a binary PPM picture")]
    NotPpm,
    #[error("not 8 bits a channel")]
    Depth,
    #[error("the picture is cut short")]
    Short,
    #[error("PNG: {0}")]
    Png(#[from] png::EncodingError),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PixelArea {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

#[derive(Clone)]
pub(super) struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

pub(super) struct Grey {
    pub width: usize,
    pub height: usize,
    pub levels: Vec<u8>,
}

fn header_fields(bytes: &[u8]) -> Option<(Vec<usize>, usize)> {
    let mut fields = Vec::new();
    let mut at = 2;
    while fields.len() < 3 {
        match bytes.get(at)? {
            b'#' => at += bytes[at..].iter().position(|&b| b == b'\n')?,
            b if b.is_ascii_whitespace() => at += 1,
            _ => {
                let digits = bytes[at..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                let text = std::str::from_utf8(&bytes[at..at + digits]).ok()?;
                fields.push(text.parse().ok()?);
                at += digits.max(1);
            }
        }
    }
    Some((fields, at + 1))
}

impl Picture {
    pub(super) fn from_ppm(mut bytes: Vec<u8>) -> Result<Picture, PictureError> {
        if !bytes.starts_with(b"P6") {
            return Err(PictureError::NotPpm);
        }
        let (fields, start) = header_fields(&bytes).ok_or(PictureError::NotPpm)?;
        if fields[2] != usize::from(u8::MAX) {
            return Err(PictureError::Depth);
        }
        let (width, height) = (fields[0], fields[1]);
        let end = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(RGB)?.checked_add(start))
            .filter(|&end| end <= bytes.len())
            .ok_or(PictureError::Short)?;
        bytes.truncate(end);
        bytes.drain(..start);
        Ok(Picture {
            width,
            height,
            rgb: bytes,
        })
    }

    #[must_use]
    pub(super) fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * self.width + x) * RGB;
        [self.rgb[at], self.rgb[at + 1], self.rgb[at + 2]]
    }

    #[must_use]
    pub(super) fn crop(&self, area: PixelArea) -> Picture {
        let left = area.left.min(self.width);
        let top = area.top.min(self.height);
        let width = area.right.clamp(left, self.width) - left;
        let height = area.bottom.clamp(top, self.height) - top;
        let mut rgb = Vec::with_capacity(width * height * RGB);
        for y in top..top + height {
            let start = (y * self.width + left) * RGB;
            rgb.extend_from_slice(&self.rgb[start..start + width * RGB]);
        }
        Picture { width, height, rgb }
    }

    #[must_use]
    pub(super) fn resized(&self, width: usize, height: usize, filter: Filter) -> Picture {
        let plane = Plane {
            width: self.width,
            height: self.height,
            channels: RGB,
            pixels: &self.rgb,
        };
        Picture {
            width,
            height,
            rgb: resample::resampled(&plane, width, height, filter),
        }
    }

    #[must_use]
    pub(super) fn grey(&self) -> Grey {
        let levels = self
            .rgb
            .chunks_exact(RGB)
            .map(|p| luma(p[0], p[1], p[2]))
            .collect();
        Grey {
            width: self.width,
            height: self.height,
            levels,
        }
    }

    #[must_use]
    pub(super) fn to_ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.rgb);
        out
    }

    pub(super) fn to_png(&self) -> Result<Vec<u8>, PictureError> {
        let mut out = Vec::new();
        let width = u32::try_from(self.width).unwrap_or(u32::MAX);
        let height = u32::try_from(self.height).unwrap_or(u32::MAX);
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&self.rgb)?;
        Ok(out)
    }
}

#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "counts of pixels: floored, never below zero, far inside usize"
)]
pub(super) fn whole(value: f64) -> usize {
    value.floor().max(0.0) as usize
}

#[must_use]
pub(super) fn luma(red: u8, green: u8, blue: u8) -> u8 {
    let weighted = u32::from(red) * LUMA_RED
        + u32::from(green) * LUMA_GREEN
        + u32::from(blue) * LUMA_BLUE
        + LUMA_ROUNDING;
    u8::try_from(weighted >> LUMA_SHIFT).unwrap_or(u8::MAX)
}

impl Grey {
    #[must_use]
    pub(super) fn median(&self) -> u8 {
        let mut counts = [0usize; 256];
        for &level in &self.levels {
            counts[usize::from(level)] += 1;
        }
        let half = self.levels.len() / 2;
        let mut seen = 0;
        for (level, count) in counts.iter().enumerate() {
            seen += count;
            if seen > half {
                return u8::try_from(level).unwrap_or(u8::MAX);
            }
        }
        u8::MAX
    }

    pub(super) fn invert(&mut self) {
        for level in &mut self.levels {
            *level = u8::MAX - *level;
        }
    }

    #[must_use]
    pub(super) fn resized(&self, width: usize, height: usize, filter: Filter) -> Grey {
        let plane = Plane {
            width: self.width,
            height: self.height,
            channels: GREY,
            pixels: &self.levels,
        };
        Grey {
            width,
            height,
            levels: resample::resampled(&plane, width, height, filter),
        }
    }

    #[must_use]
    pub(super) fn to_pgm(&self) -> Vec<u8> {
        let mut out = format!("P5\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.levels);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_grim_writes() {
        let mut bytes = b"P6\n2 1\n255\n".to_vec();
        bytes.extend_from_slice(&[255, 0, 0, 0, 0, 255]);
        let picture = Picture::from_ppm(bytes).unwrap();
        assert_eq!((picture.width, picture.height), (2, 1));
        assert_eq!(picture.pixel(1, 0), [0, 0, 255]);
        assert_eq!(
            Picture::from_ppm(picture.to_ppm()).unwrap().rgb,
            picture.rgb
        );
    }

    #[test]
    fn a_size_the_file_has_no_room_for_is_refused() {
        for head in ["P6\n9 9\n255\n", "P6\n9999999999999 9999999999999\n255\n"] {
            let read = Picture::from_ppm(head.as_bytes().to_vec());
            assert!(matches!(read, Err(PictureError::Short)), "{head:?}");
        }
    }

    #[test]
    fn grey_uses_the_luma_weights() {
        assert_eq!(luma(255, 255, 255), 255);
        assert_eq!(luma(255, 0, 0), 76);
        assert_eq!(luma(0, 255, 0), 150);
        assert_eq!(luma(0, 0, 255), 29);
    }

    #[test]
    fn crop_keeps_inside_the_picture() {
        let picture = Picture {
            width: 4,
            height: 4,
            rgb: (0..48).collect(),
        };
        let area = PixelArea {
            left: 2,
            top: 3,
            right: 9,
            bottom: 9,
        };
        let cut = picture.crop(area);
        assert_eq!((cut.width, cut.height), (2, 1));
        assert_eq!(cut.pixel(0, 0), picture.pixel(2, 3));
    }
}
