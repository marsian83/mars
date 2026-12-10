const MAGNET_REACH: f64 = 80.0;
pub(super) const SHARED_EDGE_SHARE: f64 = 0.2;
const OVERLAP_SLACK: f64 = 0.5;
pub(super) const TOUCH_SLACK: f64 = 1.0;
const FARTHEST_COORDINATE: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Size {
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rect {
    pub at: Point,
    pub size: Size,
}

#[derive(Clone, Copy, Debug)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Area {
    fn of(rect: Rect) -> Area {
        Area {
            x: f64::from(rect.at.x),
            y: f64::from(rect.at.y),
            width: f64::from(rect.size.width),
            height: f64::from(rect.size.height),
        }
    }

    fn right(self) -> f64 {
        self.x + self.width
    }

    fn bottom(self) -> f64 {
        self.y + self.height
    }

    fn overlaps(self, other: Area) -> bool {
        self.x < other.right() - OVERLAP_SLACK
            && other.x < self.right() - OVERLAP_SLACK
            && self.y < other.bottom() - OVERLAP_SLACK
            && other.y < self.bottom() - OVERLAP_SLACK
    }

    fn shares_an_edge_with(self, other: Area) -> bool {
        let rows_shared = self.bottom().min(other.bottom()) - self.y.max(other.y);
        let columns_shared = self.right().min(other.right()) - self.x.max(other.x);
        let side_by_side = rows_shared > TOUCH_SLACK
            && ((self.right() - other.x).abs() < TOUCH_SLACK
                || (other.right() - self.x).abs() < TOUCH_SLACK);
        let stacked = columns_shared > TOUCH_SLACK
            && ((self.bottom() - other.y).abs() < TOUCH_SLACK
                || (other.bottom() - self.y).abs() < TOUCH_SLACK);
        side_by_side || stacked
    }
}

impl Rect {
    #[must_use]
    pub(super) fn right(self) -> i32 {
        self.at.x + self.size.width
    }

    #[must_use]
    pub(super) fn bottom(self) -> i32 {
        self.at.y + self.size.height
    }

    #[must_use]
    pub(super) fn overlaps(self, other: Rect) -> bool {
        Area::of(self).overlaps(Area::of(other))
    }

    #[must_use]
    pub(super) fn shares_an_edge_with(self, other: Rect) -> bool {
        Area::of(self).shares_an_edge_with(Area::of(other))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "floored and clamped to a range an i32 holds first"
)]
fn whole(value: f64) -> i32 {
    (value + 0.5)
        .floor()
        .clamp(-FARTHEST_COORDINATE, FARTHEST_COORDINATE) as i32
}

fn along(held: f64, length: f64, other_start: f64, other_length: f64) -> f64 {
    let kept_shared = length.min(other_length) * SHARED_EDGE_SHARE;
    let lowest = other_start - length + kept_shared;
    let highest = other_start + other_length - kept_shared;
    let clamped = held.min(highest).max(lowest);
    let magnets = [
        other_start,
        other_start + other_length - length,
        other_start + (other_length - length) / 2.0,
    ];
    magnets
        .into_iter()
        .find(|magnet| (clamped - magnet).abs() < MAGNET_REACH)
        .unwrap_or(clamped)
}

#[must_use]
pub(super) fn snap(moving: Size, held: Point, others: &[Rect]) -> Point {
    let Some(rightmost) = others
        .iter()
        .copied()
        .reduce(|a, b| if a.right() > b.right() { a } else { b })
    else {
        return Point::default();
    };
    let held_x = f64::from(held.x);
    let held_y = f64::from(held.y);
    let width = f64::from(moving.width);
    let height = f64::from(moving.height);
    let areas: Vec<Area> = others.iter().copied().map(Area::of).collect();
    let mut nearest: Option<(f64, f64, f64)> = None;
    for other in &areas {
        let y = along(held_y, height, other.y, other.height);
        let x = along(held_x, width, other.x, other.width);
        let candidates = [
            (other.right(), y),
            (other.x - width, y),
            (x, other.bottom()),
            (x, other.y - height),
        ];
        for (x, y) in candidates {
            let landing = Area {
                x,
                y,
                width,
                height,
            };
            if areas.iter().any(|area| landing.overlaps(*area)) {
                continue;
            }
            let distance = (x - held_x).hypot(y - held_y);
            if nearest.is_none_or(|(_, _, best)| distance < best) {
                nearest = Some((x, y, distance));
            }
        }
    }
    match nearest {
        Some((x, y, _)) => Point {
            x: whole(x),
            y: whole(y),
        },
        None => Point {
            x: rightmost.right(),
            y: rightmost.at.y,
        },
    }
}

#[must_use]
pub(super) fn settled(fixed: Rect, rest: &[Rect]) -> Vec<Point> {
    let mut placed = vec![fixed];
    let mut landed: Vec<Option<Point>> = vec![None; rest.len()];
    while let Some(index) = next_to_place(&placed, rest, &landed) {
        let rect = rest[index];
        let at = if fits_among(rect, &placed) {
            rect.at
        } else {
            snap(rect.size, rect.at, &placed)
        };
        landed[index] = Some(at);
        placed.push(Rect {
            at,
            size: rect.size,
        });
    }
    landed.into_iter().flatten().collect()
}

fn fits_among(rect: Rect, placed: &[Rect]) -> bool {
    !placed.iter().any(|other| rect.overlaps(*other))
        && placed.iter().any(|other| rect.shares_an_edge_with(*other))
}

fn next_to_place(placed: &[Rect], rest: &[Rect], landed: &[Option<Point>]) -> Option<usize> {
    let waiting = || (0..rest.len()).filter(|index| landed[*index].is_none());
    if let Some(fitting) = waiting().find(|index| fits_among(rest[*index], placed)) {
        return Some(fitting);
    }
    let first = placed[0].at;
    let distance = |index: &usize| {
        let at = rest[*index].at;
        f64::from(at.x - first.x).hypot(f64::from(at.y - first.y))
    };
    waiting().reduce(|a, b| if distance(&b) < distance(&a) { b } else { a })
}

#[must_use]
pub(super) fn origin_of(rects: &[Rect]) -> Point {
    Point {
        x: rects.iter().map(|rect| rect.at.x).min().unwrap_or(0),
        y: rects.iter().map(|rect| rect.at.y).min().unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde_json::Value;

    use super::*;

    fn number(value: &Value, key: &str) -> i32 {
        i32::try_from(value[key].as_i64().unwrap()).unwrap()
    }

    fn rect(value: &Value) -> Rect {
        Rect {
            at: Point {
                x: number(value, "x"),
                y: number(value, "y"),
            },
            size: Size {
                width: number(value, "w"),
                height: number(value, "h"),
            },
        }
    }

    fn rect_at(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            at: Point { x, y },
            size: Size { width, height },
        }
    }

    #[test]
    fn snap_lands_where_the_shared_fixture_says() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../daemon/tests/fixtures/arrangement/snap.json");
        let cases: Value = serde_json::from_str(&fs::read_to_string(fixture).unwrap()).unwrap();
        let cases = cases.as_array().unwrap();
        assert_eq!(cases.len(), 105);
        for case in cases {
            let moving = Size {
                width: number(&case["moving"], "w"),
                height: number(&case["moving"], "h"),
            };
            let held = Point {
                x: number(&case["at"], "x"),
                y: number(&case["at"], "y"),
            };
            let others: Vec<Rect> = case["others"]
                .as_array()
                .unwrap()
                .iter()
                .map(rect)
                .collect();
            let lands = Point {
                x: number(&case["lands"], "x"),
                y: number(&case["lands"], "y"),
            };
            assert_eq!(snap(moving, held, &others), lands, "{case}");
        }
    }

    #[test]
    fn a_centred_landing_rounds_half_up() {
        let others = [rect_at(0, 0, 1801, 1125)];
        let landed = snap(
            Size {
                width: 1000,
                height: 500,
            },
            Point { x: 400, y: 1200 },
            &others,
        );
        assert_eq!(landed, Point { x: 401, y: 1125 });
    }

    #[test]
    fn settling_keeps_what_touches_and_moves_what_overlaps_or_floats() {
        let fixed = rect_at(0, 0, 1800, 1125);
        let touching = rect_at(1800, 0, 1920, 1080);
        let overlapping = rect_at(100, 100, 1920, 1080);
        let floating = rect_at(-5000, 4000, 1000, 1000);
        let landed = settled(fixed, &[touching, overlapping, floating]);
        assert_eq!(landed[0], touching.at);
        let mut placed = vec![fixed];
        for (index, at) in landed.iter().enumerate() {
            let size = [touching, overlapping, floating][index].size;
            let moved = Rect { at: *at, size };
            assert!(
                !placed.iter().any(|other| moved.overlaps(*other)),
                "{moved:?}"
            );
            assert!(
                placed.iter().any(|other| moved.shares_an_edge_with(*other)),
                "{moved:?}"
            );
            placed.push(moved);
        }
    }

    #[test]
    fn the_origin_is_the_top_left_of_everything() {
        let rects = [
            rect_at(6064, 3273, 1800, 1125),
            rect_at(4144, 2000, 1920, 1080),
        ];
        assert_eq!(origin_of(&rects), Point { x: 4144, y: 2000 });
    }
}
