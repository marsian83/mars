use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

const FARTHEST_PIXEL: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "[i32; 4]", try_from = "Value")]
pub struct IconRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IconRect {
    #[must_use]
    pub fn of_json(value: &Value) -> Option<IconRect> {
        let [x, y, w, h] = value.as_array()?.as_slice() else {
            return None;
        };
        let rect = IconRect {
            x: whole_pixel(x)?,
            y: whole_pixel(y)?,
            w: whole_pixel(w)?,
            h: whole_pixel(h)?,
        };
        (rect.w > 0 && rect.h > 0).then_some(rect)
    }
}

#[derive(Debug, Error)]
#[error("an icon's rect is [x, y, w, h] in logical pixels, with a size")]
pub struct NotAnIconRect;

impl From<IconRect> for [i32; 4] {
    fn from(rect: IconRect) -> [i32; 4] {
        [rect.x, rect.y, rect.w, rect.h]
    }
}

impl TryFrom<Value> for IconRect {
    type Error = NotAnIconRect;

    fn try_from(value: Value) -> Result<IconRect, NotAnIconRect> {
        IconRect::of_json(&value).ok_or(NotAnIconRect)
    }
}

impl fmt::Display for IconRect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{},{},{},{}", self.x, self.y, self.w, self.h)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounded and checked to lie within a million pixels first"
)]
fn whole_pixel(value: &Value) -> Option<i32> {
    let rounded = value.as_f64()?.round();
    (rounded.abs() <= FARTHEST_PIXEL).then_some(rounded as i32)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_rect_is_four_numbers_rounded_to_whole_pixels_and_written_with_commas() {
        let rect = IconRect::of_json(&json!([10.4, 1040.6, 48, 48])).unwrap();
        assert_eq!(
            rect,
            IconRect {
                x: 10,
                y: 1041,
                w: 48,
                h: 48
            }
        );
        assert_eq!(rect.to_string(), "10,1041,48,48");
        assert_eq!(
            IconRect::of_json(&json!([-20, 0, 1, 1])).map(|rect| rect.to_string()),
            Some("-20,0,1,1".into())
        );
    }

    #[test]
    fn a_rect_goes_between_modules_as_the_same_four_numbers_the_ui_sends() {
        let rect = IconRect {
            x: -20,
            y: 1030,
            w: 48,
            h: 48,
        };
        let sent = serde_json::to_value(rect).unwrap();
        assert_eq!(sent, json!([-20, 1030, 48, 48]));
        assert_eq!(serde_json::from_value::<IconRect>(sent).unwrap(), rect);
        let named = json!({"x": 1, "y": 2, "w": 3, "h": 4});
        assert!(serde_json::from_value::<IconRect>(named).is_err());
    }

    #[test]
    fn anything_but_four_numbers_with_a_size_is_no_rect() {
        for value in [
            json!([1, 2, 3]),
            json!([1, 2, 3, 4, 5]),
            json!([1, 2, "3", 4]),
            json!({"x": 1, "y": 2, "w": 3, "h": 4}),
            json!([1, 2, 0, 4]),
            json!([1, 2, 3, -4]),
            json!([1e12, 2, 3, 4]),
            json!(null),
        ] {
            assert_eq!(IconRect::of_json(&value), None, "{value}");
        }
    }
}
