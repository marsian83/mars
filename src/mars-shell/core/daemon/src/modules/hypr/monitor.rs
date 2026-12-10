use serde_json::Value;

const SMALLEST_SCALE: f64 = 0.25;
const UNSCALED: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogicalSize {
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub focused: bool,
    pub x: i32,
    pub y: i32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub transform: u8,
    pub scale: f64,
    pub active_workspace: Option<i64>,
    pub reserved: [i64; 4],
}

impl Monitor {
    #[must_use]
    pub fn all(answer: &Value) -> Vec<Monitor> {
        answer
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Monitor::from_hyprland)
            .collect()
    }

    #[must_use]
    pub fn from_hyprland(monitor: &Value) -> Option<Monitor> {
        let whole = |key: &str| monitor.get(key).and_then(Value::as_i64).unwrap_or(0);
        let pixels = |key: &str| u32::try_from(whole(key)).unwrap_or(0);
        let position = |key: &str| i32::try_from(whole(key)).unwrap_or(0);
        let reserved = |side: usize| {
            monitor
                .get("reserved")
                .and_then(|r| r.get(side))
                .and_then(Value::as_i64)
                .unwrap_or(0)
        };
        Some(Monitor {
            name: monitor.get("name")?.as_str()?.to_string(),
            focused: monitor.get("focused").and_then(Value::as_bool) == Some(true),
            x: position("x"),
            y: position("y"),
            pixel_width: pixels("width"),
            pixel_height: pixels("height"),
            transform: u8::try_from(whole("transform")).unwrap_or(0),
            scale: usable_scale(
                monitor
                    .get("scale")
                    .and_then(Value::as_f64)
                    .unwrap_or(UNSCALED),
            ),
            active_workspace: monitor
                .pointer("/activeWorkspace/id")
                .and_then(Value::as_i64),
            reserved: [reserved(0), reserved(1), reserved(2), reserved(3)],
        })
    }

    #[must_use]
    pub fn logical_size(&self) -> LogicalSize {
        logical_size(
            self.pixel_width,
            self.pixel_height,
            self.scale,
            self.transform,
        )
    }
}

#[must_use]
pub fn focused_or_first(monitors: &[Monitor]) -> Option<&Monitor> {
    monitors
        .iter()
        .find(|m| m.focused)
        .or_else(|| monitors.first())
}

#[must_use]
pub fn sideways(transform: u8) -> bool {
    transform % 2 == 1
}

#[must_use]
pub fn usable_scale(scale: f64) -> f64 {
    scale.max(SMALLEST_SCALE)
}

#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "a mode is a few thousand pixels across, and the scale at least a quarter"
)]
pub fn logical_size(pixel_width: u32, pixel_height: u32, scale: f64, transform: u8) -> LogicalSize {
    let scale = usable_scale(scale);
    let width = (f64::from(pixel_width) / scale).round() as i32;
    let height = (f64::from(pixel_height) / scale).round() as i32;
    if sideways(transform) {
        LogicalSize {
            width: height,
            height: width,
        }
    } else {
        LogicalSize { width, height }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parsed(fields: &Value) -> Monitor {
        Monitor::from_hyprland(fields).unwrap()
    }

    #[test]
    fn an_upright_monitor_divides_its_pixels_by_the_scale() {
        let monitor =
            parsed(&json!({"name": "eDP-1", "width": 2880, "height": 1800, "scale": 1.6}));
        assert_eq!(
            monitor.logical_size(),
            LogicalSize {
                width: 1800,
                height: 1125
            }
        );
    }

    #[test]
    fn a_rotated_monitor_swaps_width_and_height() {
        for transform in [1, 3, 5, 7] {
            let monitor = parsed(&json!({"name": "DP-1", "width": 2560, "height": 1440,
                                        "scale": 1.0, "transform": transform}));
            assert_eq!(
                monitor.logical_size(),
                LogicalSize {
                    width: 1440,
                    height: 2560
                },
                "transform {transform}"
            );
        }
        let flipped = parsed(&json!({"name": "DP-1", "width": 2560, "height": 1440,
                                    "scale": 1.0, "transform": 2}));
        assert_eq!(flipped.logical_size().width, 2560);
    }

    #[test]
    fn a_fractional_scale_rounds_to_whole_logical_pixels() {
        let monitor = parsed(&json!({"name": "eDP-1", "width": 1920, "height": 1080,
                                    "scale": 1.333_333}));
        assert_eq!(
            monitor.logical_size(),
            LogicalSize {
                width: 1440,
                height: 810
            }
        );
    }

    #[test]
    fn a_rotated_fractional_monitor_scales_then_swaps() {
        let monitor = parsed(&json!({"name": "HDMI-A-1", "width": 3840, "height": 2160,
                                    "scale": 1.5, "transform": 1}));
        assert_eq!(
            monitor.logical_size(),
            LogicalSize {
                width: 1440,
                height: 2560
            }
        );
    }

    #[test]
    fn a_zero_or_missing_scale_never_divides_by_zero() {
        let zero = parsed(&json!({"name": "DP-2", "width": 1920, "height": 1080, "scale": 0.0}));
        assert_eq!(zero.logical_size().width, 7680);
        let missing = parsed(&json!({"name": "DP-2", "width": 1920, "height": 1080}));
        assert_eq!(missing.logical_size().width, 1920);
    }

    #[test]
    fn the_focused_monitor_wins_and_the_first_stands_in() {
        let monitors = Monitor::all(&json!([
            {"name": "DP-1", "focused": false},
            {"name": "eDP-1", "focused": true},
            {"focused": true},
        ]));
        assert_eq!(monitors.len(), 2);
        assert_eq!(focused_or_first(&monitors).unwrap().name, "eDP-1");
        assert_eq!(focused_or_first(&monitors[..1]).unwrap().name, "DP-1");
        assert!(focused_or_first(&[]).is_none());
    }
}
