use crate::picture::Channels;
use crate::picture::Picture;
use crate::size::Size;

const ALPHA: usize = 3;

fn span(index: usize, from: usize, to: usize) -> (usize, usize) {
    let start = index * from / to;
    let end = ((index + 1) * from / to).max(start + 1);
    (start, end)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "an average of u8 samples fits u8"
)]
fn average(sum: u64, count: u64) -> u8 {
    (sum + count / 2).checked_div(count).unwrap_or(0) as u8
}

impl Picture {
    #[must_use]
    pub fn resized(&self, size: Size) -> Picture {
        let channels = self.channels.count();
        let row_bytes = self.width * channels;
        let mut samples = Vec::with_capacity(size.width * size.height * channels);
        let mut sums = vec![0_u64; channels.min(ALPHA)];
        for out_y in 0..size.height {
            let (top, bottom) = span(out_y, self.height, size.height);
            for out_x in 0..size.width {
                let (left, right) = span(out_x, self.width, size.width);
                sums.fill(0);
                let mut weights = 0;
                for source_y in top..bottom {
                    let start = source_y * row_bytes;
                    let block = &self.samples[start + left * channels..start + right * channels];
                    for pixel in block.chunks_exact(channels) {
                        let weight = pixel.get(ALPHA).map_or(1, |&alpha| u64::from(alpha));
                        weights += weight;
                        for (sum, sample) in sums.iter_mut().zip(pixel) {
                            *sum += u64::from(*sample) * weight;
                        }
                    }
                }
                let count = u64::try_from((bottom - top) * (right - left)).unwrap_or(u64::MAX);
                samples.extend(sums.iter().map(|&sum| average(sum, weights)));
                if self.channels == Channels::Rgba {
                    samples.push(average(weights, count));
                }
            }
        }
        Picture {
            width: size.width,
            height: size.height,
            channels: self.channels,
            samples,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_averages_each_block() {
        let picture = Picture {
            width: 2,
            height: 2,
            channels: Channels::Grey,
            samples: vec![0, 100, 200, 100],
        };
        let one = picture.resized(Size {
            width: 1,
            height: 1,
        });
        assert_eq!(one.samples, [100]);
    }

    #[test]
    fn the_colour_under_clear_pixels_stays_out_of_the_average() {
        let picture = Picture {
            width: 4,
            height: 1,
            channels: Channels::Rgba,
            samples: vec![200, 100, 0, 255, 0, 255, 0, 0, 9, 9, 9, 0, 7, 7, 7, 0],
        };
        let half = picture.resized(Size {
            width: 2,
            height: 1,
        });
        assert_eq!(half.samples, [200, 100, 0, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn enlarging_repeats_each_pixel() {
        let picture = Picture {
            width: 2,
            height: 1,
            channels: Channels::Grey,
            samples: vec![10, 250],
        };
        let wide = picture.resized(Size {
            width: 4,
            height: 2,
        });
        assert_eq!(wide.samples, [10, 10, 250, 250, 10, 10, 250, 250]);
    }
}
