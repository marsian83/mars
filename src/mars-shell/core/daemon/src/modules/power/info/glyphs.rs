use crate::util::py;

pub(crate) const GLYPHS: [&str; 10] = ["󰁺", "󰁻", "󰁼", "󰁽", "󰁾", "󰁿", "󰂀", "󰂁", "󰂂", "󰁹"];
pub(crate) const GLYPHS_CHARGING: [&str; 10] = ["󰢜", "󰂆", "󰂇", "󰂈", "󰢝", "󰂉", "󰢞", "󰂊", "󰂋", "󰂅"];
pub(crate) const GLYPH_PLUGGED: &str = "\u{F06A5}";

#[must_use]
pub(crate) fn glyph(set: &[&'static str; 10], capacity: i64) -> &'static str {
    let level = py::floordiv(capacity, 10).min(9);
    let index = if level < 0 {
        (10 + level).max(0)
    } else {
        level
    };
    set[usize::try_from(index).expect("a glyph index clamped to 0..=9")]
}
