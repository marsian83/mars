use crate::chain;
use crate::chain::Shown;

pub const LANDING_INSIDE_LAYOUT_PX: f64 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    #[must_use]
    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    #[must_use]
    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }

    #[must_use]
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl Side {
    #[must_use]
    pub fn is_horizontal(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }

    #[must_use]
    pub fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Above => Side::Below,
            Side::Below => Side::Above,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub side: Side,
    pub across: i32,
    pub from: i32,
    pub to: i32,
}

impl Edge {
    #[must_use]
    pub fn laptop_side(&self) -> i32 {
        match self.side {
            Side::Right | Side::Below => self.across - 1,
            Side::Left | Side::Above => self.across,
        }
    }

    #[must_use]
    pub fn landing(&self, cursor: (f64, f64)) -> (f64, f64) {
        let inward = match self.side {
            Side::Left | Side::Above => LANDING_INSIDE_LAYOUT_PX,
            Side::Right | Side::Below => -LANDING_INSIDE_LAYOUT_PX,
        };
        let across = f64::from(self.laptop_side()) + inward;
        let along = |along: f64| along.clamp(f64::from(self.from), f64::from(self.to));
        if self.side.is_horizontal() {
            (across, along(cursor.1))
        } else {
            (along(cursor.0), across)
        }
    }

    #[must_use]
    pub fn portal_line(&self) -> (i32, i32, i32, i32) {
        if self.side.is_horizontal() {
            (self.across, self.from, self.across, self.to)
        } else {
            (self.from, self.across, self.to, self.across)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stretch {
    pub device: String,
    pub edge: Edge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Barrier {
    pub id: u32,
    pub edge: Edge,
    pub stretches: Vec<Stretch>,
}

impl Barrier {
    #[must_use]
    pub fn entry(&self, cursor: (f64, f64)) -> Option<(&Stretch, (f64, f64))> {
        let along = if self.edge.side.is_horizontal() {
            cursor.1
        } else {
            cursor.0
        };
        let distance = |stretch: &Stretch| {
            let (from, to) = (f64::from(stretch.edge.from), f64::from(stretch.edge.to));
            (from - along).max(along - to).max(0.0)
        };
        let stretch = self
            .stretches
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        let clamped = along.clamp(f64::from(stretch.edge.from), f64::from(stretch.edge.to));
        let cursor = if self.edge.side.is_horizontal() {
            (cursor.0, clamped)
        } else {
            (clamped, cursor.1)
        };
        Some((stretch, cursor))
    }

    pub fn devices(&self) -> impl Iterator<Item = &str> {
        self.stretches.iter().map(|stretch| stretch.device.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    pub device: String,
    pub side: Side,
    pub screen: Rect,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub barriers: Vec<Barrier>,
    pub blocked: Vec<Blocked>,
}

const SIDES: [Side; 4] = [Side::Right, Side::Left, Side::Below, Side::Above];

fn overlap(start_a: i32, end_a: i32, start_b: i32, end_b: i32) -> Option<(i32, i32)> {
    let start = start_a.max(start_b);
    let end = end_a.min(end_b);
    (end > start).then_some((start, end - 1))
}

#[must_use]
pub fn whole_side(zone: &Rect, side: Side) -> Edge {
    let (across, from, to) = match side {
        Side::Right => (zone.right(), zone.y, zone.bottom() - 1),
        Side::Left => (zone.x, zone.y, zone.bottom() - 1),
        Side::Below => (zone.bottom(), zone.x, zone.right() - 1),
        Side::Above => (zone.y, zone.x, zone.right() - 1),
    };
    Edge {
        side,
        across,
        from,
        to,
    }
}

fn faces(zone: &Rect, side: Side, other: &Rect) -> bool {
    let (meets, start, end, other_start, other_end) = match side {
        Side::Right => (
            other.x == zone.right(),
            zone.y,
            zone.bottom(),
            other.y,
            other.bottom(),
        ),
        Side::Left => (
            other.right() == zone.x,
            zone.y,
            zone.bottom(),
            other.y,
            other.bottom(),
        ),
        Side::Below => (
            other.y == zone.bottom(),
            zone.x,
            zone.right(),
            other.x,
            other.right(),
        ),
        Side::Above => (
            other.bottom() == zone.y,
            zone.x,
            zone.right(),
            other.x,
            other.right(),
        ),
    };
    meets && start < other_end && other_start < end
}

#[must_use]
pub fn touching(zone: &Rect, device: &Rect) -> Option<Edge> {
    let side = SIDES.into_iter().find(|side| faces(zone, *side, device))?;
    let line = whole_side(zone, side);
    let (from, to) = if side.is_horizontal() {
        overlap(zone.y, zone.bottom(), device.y, device.bottom())?
    } else {
        overlap(zone.x, zone.right(), device.x, device.right())?
    };
    Some(Edge { from, to, ..line })
}

fn stretches_on(zone: &Rect, side: Side, places: &[(&str, Rect)], shown: &[Shown]) -> Vec<Stretch> {
    let direct: Vec<Stretch> = places
        .iter()
        .filter_map(|(device, place)| {
            touching(zone, place)
                .filter(|edge| edge.side == side)
                .map(|edge| Stretch {
                    device: (*device).to_owned(),
                    edge,
                })
        })
        .collect();
    let through_outputs: Vec<Stretch> = shown
        .iter()
        .filter(|shown| shown.output == *zone)
        .flat_map(|shown| {
            places.iter().filter_map(move |(device, place)| {
                chain::neighbour(&shown.place, place)
                    .filter(|edge| edge.side == side)
                    .map(|edge| Stretch {
                        device: (*device).to_owned(),
                        edge: shown.edge_on_output(edge),
                    })
            })
        })
        .filter(|stretch| direct.iter().all(|other| other.device != stretch.device))
        .collect();
    direct.into_iter().chain(through_outputs).collect()
}

#[must_use]
pub fn barriers<'a>(
    zones: &[Rect],
    places: impl IntoIterator<Item = (&'a str, Rect)>,
    shown: &[Shown],
) -> Plan {
    let places: Vec<(&str, Rect)> = places.into_iter().collect();
    let mut plan = Plan::default();
    for (index, zone) in zones.iter().enumerate() {
        for side in SIDES {
            let stretches = stretches_on(zone, side, &places, shown);
            if stretches.is_empty() {
                continue;
            }
            let shared = zones
                .iter()
                .enumerate()
                .any(|(other, screen)| other != index && faces(zone, side, screen));
            if shared {
                plan.blocked
                    .extend(stretches.into_iter().map(|stretch| Blocked {
                        device: stretch.device,
                        side,
                        screen: *zone,
                    }));
                continue;
            }
            let id = u32::try_from(plan.barriers.len() + 1).unwrap_or(u32::MAX);
            plan.barriers.push(Barrier {
                id,
                edge: whole_side(zone, side),
                stretches,
            });
        }
    }
    plan
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Valid,
    Partial,
    Invalid,
}

fn against(screen: &Rect, (x1, y1, x2, y2): (i32, i32, i32, i32)) -> Verdict {
    let (left, top) = (screen.x, screen.y);
    let (right, bottom) = (screen.x + screen.width - 1, screen.y + screen.height - 1);
    let (across, start, end, near, far, first, last) = if x1 == x2 {
        (x1, y1, y2, left, right, top, bottom)
    } else {
        (y1, x1, x2, top, bottom, left, right)
    };
    if across != near && across != far + 1 {
        return Verdict::Invalid;
    }
    if start == first && end == last {
        return Verdict::Valid;
    }
    if (first..=last).contains(&start) || (first..=last).contains(&end) {
        Verdict::Partial
    } else {
        Verdict::Invalid
    }
}

#[must_use]
pub fn valid_for_hyprland(screens: &[Rect], line: (i32, i32, i32, i32)) -> bool {
    let (x1, y1, x2, y2) = line;
    if (x1 != x2 && y1 != y2) || (x1 == x2 && y1 == y2) {
        return false;
    }
    let line = (x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2));
    let verdicts: Vec<Verdict> = screens.iter().map(|screen| against(screen, line)).collect();
    let valid = verdicts.iter().filter(|v| **v == Verdict::Valid).count();
    valid == 1 && !verdicts.contains(&Verdict::Partial)
}

#[cfg(test)]
mod tests;
