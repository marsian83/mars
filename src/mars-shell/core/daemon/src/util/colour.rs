const CHANNEL_MAX: f64 = 255.0;
const ONE_THIRD: f64 = 1.0 / 3.0;
const ONE_SIXTH: f64 = 1.0 / 6.0;
const TWO_THIRDS: f64 = 2.0 / 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hls {
    pub hue: f64,
    pub lightness: f64,
    pub saturation: f64,
}

impl Rgba {
    #[must_use]
    pub fn from_hex(text: &str) -> Option<Rgba> {
        let digits = text.strip_prefix('#')?;
        if !digits.is_ascii() || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let doubled: String;
        let digits = if digits.len() == 3 {
            doubled = digits.chars().flat_map(|c| [c, c]).collect();
            doubled.as_str()
        } else {
            digits
        };
        let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
        match digits.len() {
            6 | 8 => Some(Rgba {
                red: channel(0)?,
                green: channel(2)?,
                blue: channel(4)?,
                alpha: if digits.len() == 8 {
                    channel(6)?
                } else {
                    u8::MAX
                },
            }),
            _ => None,
        }
    }

    #[must_use]
    pub fn from_rrggbb(text: &str) -> Option<Rgba> {
        (text.len() == "#RRGGBB".len())
            .then(|| Rgba::from_hex(text))
            .flatten()
    }

    #[must_use]
    pub fn is_opaque(self) -> bool {
        self.alpha == u8::MAX
    }

    #[must_use]
    pub fn units(self) -> [f64; 3] {
        [self.red, self.green, self.blue].map(|channel| f64::from(channel) / CHANNEL_MAX)
    }

    #[must_use]
    pub fn alpha_unit(self) -> f64 {
        f64::from(self.alpha) / CHANNEL_MAX
    }

    #[must_use]
    pub fn hex(self) -> String {
        hex([self.red, self.green, self.blue])
    }
}

#[must_use]
pub fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

#[expect(
    clippy::float_cmp,
    reason = "max and min are one of the channels themselves, compared as colorsys does"
)]
#[must_use]
pub fn hls_of(rgb: [f64; 3]) -> Hls {
    let [r, g, b] = rgb;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let sum = max + min;
    let range = max - min;
    let lightness = sum / 2.0;
    if min == max {
        return Hls {
            hue: 0.0,
            lightness,
            saturation: 0.0,
        };
    }
    let saturation = if lightness <= 0.5 {
        range / sum
    } else {
        range / (2.0 - max - min)
    };
    let (rc, gc, bc) = ((max - r) / range, (max - g) / range, (max - b) / range);
    let hue = if r == max {
        bc - gc
    } else if g == max {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    Hls {
        hue: (hue / 6.0).rem_euclid(1.0),
        lightness,
        saturation,
    }
}

fn channel(m1: f64, m2: f64, hue: f64) -> f64 {
    let hue = hue.rem_euclid(1.0);
    if hue < ONE_SIXTH {
        m1 + (m2 - m1) * hue * 6.0
    } else if hue < 0.5 {
        m2
    } else if hue < TWO_THIRDS {
        m1 + (m2 - m1) * (TWO_THIRDS - hue) * 6.0
    } else {
        m1
    }
}

#[must_use]
pub fn rgb_of(hls: Hls) -> [f64; 3] {
    let Hls {
        hue,
        lightness: l,
        saturation: s,
    } = hls;
    if s == 0.0 {
        return [l; 3];
    }
    let m2 = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let m1 = 2.0 * l - m2;
    [
        channel(m1, m2, hue + ONE_THIRD),
        channel(m1, m2, hue),
        channel(m1, m2, hue - ONE_THIRD),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_three_six_and_eight_digit_hex() {
        let wanted = Rgba {
            red: 0xaa,
            green: 0xbb,
            blue: 0xcc,
            alpha: 0xff,
        };
        assert_eq!(Rgba::from_hex("#abc"), Some(wanted));
        assert_eq!(Rgba::from_hex("#AABBCC"), Some(wanted));
        assert_eq!(Rgba::from_hex("#aabbcc80").unwrap().alpha, 0x80);
        for refused in ["abc", " #abc", "#abcd", "#abcdef0", "#ggg", "#é€"] {
            assert_eq!(Rgba::from_hex(refused), None, "{refused}");
        }
    }

    #[test]
    fn hls_round_trips_a_colour() {
        let units = Rgba::from_hex("#3a7bd5").unwrap().units();
        let back = rgb_of(hls_of(units));
        for (a, b) in units.iter().zip(back) {
            assert!((a - b).abs() < 1e-9);
        }
    }
}
