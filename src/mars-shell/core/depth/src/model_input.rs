use mars_picture::{Channels, Picture, Size};

const SHORT_SIDE: usize = 322;
const LONGEST_SIDE: usize = 1036;
const PATCH: usize = 14;
const RGB: usize = 3;
const MEAN: [f32; RGB] = [0.485, 0.456, 0.406];
const DEVIATION: [f32; RGB] = [0.229, 0.224, 0.225];

pub(crate) struct ModelInput {
    pub size: Size,
    pub planes: Vec<f32>,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a positive side, rounded first, far below f64's exact range"
)]
fn long_side(long: usize, short: usize) -> usize {
    let patches = (SHORT_SIDE as f64 * long as f64 / short as f64 / PATCH as f64).round();
    (patches as usize * PATCH).clamp(SHORT_SIDE, LONGEST_SIDE)
}

#[must_use]
pub(crate) fn model_size(width: usize, height: usize) -> Size {
    if width >= height {
        Size {
            width: long_side(width, height),
            height: SHORT_SIDE,
        }
    } else {
        Size {
            width: SHORT_SIDE,
            height: long_side(height, width),
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a sample scaled by an alpha of at most 255, then divided by 255, fits u8"
)]
fn over_black(picture: Picture) -> Picture {
    if picture.channels != Channels::Rgba {
        return picture;
    }
    let mut samples = Vec::with_capacity(picture.width * picture.height * RGB);
    for pixel in picture.samples.chunks_exact(Channels::Rgba.count()) {
        let alpha = u32::from(pixel[RGB]);
        let colour = pixel[..RGB].iter();
        samples.extend(colour.map(|&sample| ((u32::from(sample) * alpha + 127) / 255) as u8));
    }
    Picture {
        channels: Channels::Rgb,
        samples,
        ..picture
    }
}

impl ModelInput {
    #[must_use]
    pub(crate) fn from_picture(picture: Picture) -> ModelInput {
        let size = model_size(picture.width, picture.height);
        let resized = over_black(picture).resized(size);
        let pixels = size.width * size.height;
        let mut planes = vec![0.0; pixels * RGB];
        let step = resized.channels.count();
        for (index, pixel) in resized.samples.chunks_exact(step).enumerate() {
            for channel in 0..RGB {
                let sample = pixel[channel.min(step - 1)];
                let level = f32::from(sample) / 255.0;
                planes[channel * pixels + index] = (level - MEAN[channel]) / DEVIATION[channel];
            }
        }
        ModelInput { size, planes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sixteen_by_ten_picture_matches_the_trial_size() {
        assert_eq!(
            model_size(3840, 2400),
            Size {
                width: 518,
                height: 322
            }
        );
    }

    #[test]
    fn a_super_wide_picture_stops_at_the_longest_side() {
        assert_eq!(
            model_size(5120, 1440),
            Size {
                width: 1036,
                height: 322
            }
        );
    }

    #[test]
    fn a_portrait_picture_keeps_its_short_side_across() {
        let size = model_size(1080, 1920);
        assert_eq!(size.width, 322);
        assert_eq!(size.height % PATCH, 0);
        assert_eq!(size.height, 574);
    }

    #[test]
    fn a_picture_laid_over_black_has_no_alpha_left() {
        let picture = Picture {
            width: 1,
            height: 1,
            channels: Channels::Rgba,
            samples: vec![255, 255, 255, 128],
        };
        let laid = over_black(picture);
        assert_eq!(laid.channels, Channels::Rgb);
        assert_eq!(laid.samples, [128, 128, 128]);
    }

    #[test]
    fn a_half_clear_pixel_is_read_over_black() {
        let picture = Picture {
            width: 1,
            height: 1,
            channels: Channels::Rgba,
            samples: vec![255, 255, 255, 128],
        };
        let input = ModelInput::from_picture(picture);
        let half = (128.0 / 255.0 - MEAN[0]) / DEVIATION[0];
        assert!((input.planes[0] - half).abs() < 1e-6);
    }
}
