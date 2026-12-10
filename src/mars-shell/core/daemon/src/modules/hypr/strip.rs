use serde_json::{Value, json};

use crate::util::py;

pub(super) const SCROLLING_LAYOUT: &str = "scrolling";
pub(super) const DIRECTION_OPTION: &str = "getoption scrolling:direction";
const RUNS_RIGHT: &str = "right";
const SLACK: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Before,
    After,
}

impl Side {
    pub(super) fn named(name: &str) -> Option<Side> {
        match name {
            "before" => Some(Side::Before),
            "after" => Some(Side::After),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Side::Before => "before",
            Side::After => "after",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Column {
    pub x: f64,
    pub width: f64,
}

#[must_use]
pub(super) fn runs_right(direction: Option<&Value>) -> bool {
    direction
        .and_then(|answer| answer.get("str"))
        .and_then(Value::as_str)
        .is_none_or(|word| word == RUNS_RIGHT)
}

#[must_use]
pub(super) fn in_strip(window: &Value) -> bool {
    !py::flag(window.get("floating"), false) && !py::flag(window.get("fullscreen"), false)
}

fn tiled_column(window: &Value) -> Option<Column> {
    in_strip(window).then(|| Column {
        x: py::number(window.get("x"), 0.0),
        width: py::number(window.get("w"), 0.0),
    })
}

fn hidden_on(column: Column, screen_width: f64, side: Side) -> bool {
    match side {
        Side::Before => column.x < -SLACK,
        Side::After => column.x + column.width > screen_width + SLACK,
    }
}

fn hidden_columns(windows: &[Value], screen_width: f64, side: Side) -> Vec<Column> {
    let mut columns: Vec<Column> = Vec::new();
    for column in windows.iter().filter_map(tiled_column) {
        let counted = columns.iter().any(|seen| (seen.x - column.x).abs() < 1.0);
        if hidden_on(column, screen_width, side) && !counted {
            columns.push(column);
        }
    }
    columns
}

#[must_use]
pub(super) fn hidden_counts(windows: &[Value], screen_width: f64) -> Value {
    json!({
        Side::Before.key(): hidden_columns(windows, screen_width, Side::Before).len(),
        Side::After.key(): hidden_columns(windows, screen_width, Side::After).len(),
    })
}

#[must_use]
pub(super) fn hides_any(counts: &Value, side: Side) -> bool {
    counts[side.key()].as_u64().is_some_and(|count| count > 0)
}

#[must_use]
pub(super) fn nearest_hidden(windows: &[Value], screen_width: f64, side: Side) -> Option<Column> {
    let hidden = hidden_columns(windows, screen_width, side).into_iter();
    match side {
        Side::Before => hidden.max_by(|a, b| a.x.total_cmp(&b.x)),
        Side::After => hidden.min_by(|a, b| a.x.total_cmp(&b.x)),
    }
}

#[must_use]
pub(super) fn shift_bringing_in(
    column: Column,
    screen_width: f64,
    edge_room: f64,
    side: Side,
) -> f64 {
    match side {
        Side::Before => edge_room - column.x,
        Side::After => screen_width - edge_room - (column.x + column.width),
    }
}

#[must_use]
pub(super) fn in_view(x: f64, y: f64, width: f64, height: f64, screen: (f64, f64)) -> bool {
    x + width > 0.0 && x < screen.0 && y + height > 0.0 && y < screen.1
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: f64 = 1920.0;

    fn tiled(x: f64, w: f64) -> Value {
        json!({"x": x, "w": w, "floating": false, "fullscreen": false})
    }

    fn strip() -> Vec<Value> {
        vec![
            tiled(-1891.0, 942.0),
            tiled(-939.0, 942.0),
            tiled(-939.0, 942.0),
            tiled(13.0, 942.0),
            tiled(965.0, 942.0),
            tiled(1917.0, 942.0),
            json!({"x": -3000.0, "w": 400.0, "floating": true, "fullscreen": false}),
        ]
    }

    #[test]
    fn columns_past_an_edge_are_counted_once_each_and_floating_windows_are_not() {
        assert_eq!(
            hidden_counts(&strip(), SCREEN),
            json!({"before": 2, "after": 1})
        );
    }

    #[test]
    fn a_column_cut_off_by_an_edge_counts_as_hidden_and_a_whole_one_does_not() {
        let cut = vec![
            tiled(1400.0, 942.0),
            tiled(-470.0, 942.0),
            tiled(13.0, 1894.0),
        ];
        assert_eq!(
            hidden_counts(&cut, SCREEN),
            json!({"before": 1, "after": 1})
        );
    }

    #[test]
    fn the_nearest_hidden_column_is_the_one_next_to_the_screen() {
        let before = nearest_hidden(&strip(), SCREEN, Side::Before).unwrap();
        let after = nearest_hidden(&strip(), SCREEN, Side::After).unwrap();
        assert!((before.x - -939.0).abs() < f64::EPSILON);
        assert!((after.x - 1917.0).abs() < f64::EPSILON);
        assert!(nearest_hidden(&[tiled(13.0, 942.0)], SCREEN, Side::After).is_none());
    }

    #[test]
    fn bringing_a_column_in_leaves_the_edge_room_beside_it() {
        let before = Column {
            x: -939.0,
            width: 942.0,
        };
        let after = Column {
            x: 1917.0,
            width: 942.0,
        };
        assert!((shift_bringing_in(before, SCREEN, 13.0, Side::Before) - 952.0).abs() < 1e-9);
        assert!((shift_bringing_in(after, SCREEN, 13.0, Side::After) - -952.0).abs() < 1e-9);
    }

    #[test]
    fn only_a_strip_running_right_is_read_as_columns() {
        assert!(runs_right(Some(&json!({"str": "right"}))));
        assert!(runs_right(None));
        assert!(!runs_right(Some(&json!({"str": "down"}))));
    }

    #[test]
    fn a_window_is_in_view_while_any_of_it_is_on_the_screen() {
        assert!(in_view(1910.0, 40.0, 942.0, 600.0, (SCREEN, 1200.0)));
        assert!(!in_view(1920.0, 40.0, 942.0, 600.0, (SCREEN, 1200.0)));
        assert!(!in_view(-942.0, 40.0, 942.0, 600.0, (SCREEN, 1200.0)));
    }
}
