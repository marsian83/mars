use std::time::Duration;
use std::time::Instant;

use serde::Deserialize;

use crate::pen::PenSample;

pub const TAP_SLOP: f64 = 0.012;
pub const PRESS_AFTER: Duration = Duration::from_millis(150);
pub const TWO_FINGER_TAP: Duration = Duration::from_millis(300);
const PRIMARY: u32 = 1;
const SECONDARY: u32 = 2;
const TERTIARY: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

impl Spot {
    fn clamped(self) -> Spot {
        Spot {
            x: self.x.clamp(0.0, 1.0),
            y: self.y.clamp(0.0, 1.0),
        }
    }

    fn distance(self, other: Spot) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    fn midpoint(self, other: Spot) -> Spot {
        Spot {
            x: f64::midpoint(self.x, other.x),
            y: f64::midpoint(self.y, other.y),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Contact {
    pub id: i64,
    pub x: f64,
    pub y: f64,
}

impl Contact {
    fn spot(self) -> Spot {
        Spot {
            x: self.x,
            y: self.y,
        }
        .clamped()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Finger,
    Stylus,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Wheel {
    #[serde(default)]
    pub dx: f64,
    #[serde(default)]
    pub dy: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Input {
    #[serde(default)]
    pub touch: Option<Vec<Contact>>,
    #[serde(default)]
    pub tool: Tool,
    #[serde(default)]
    pub cancel: bool,
    #[serde(default)]
    pub pointer: Option<Spot>,
    #[serde(default)]
    pub buttons: u32,
    #[serde(default)]
    pub wheel: Option<Wheel>,
    #[serde(default)]
    pub pen: Option<PenSample>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Move(Spot),
    Press(Button),
    Release(Button),
    Scroll { dx: f64, dy: f64 },
    Wheel { dx: f64, dy: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Touching {
    id: i64,
    down: Spot,
    at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Scrolling {
    last: Spot,
    first: Spot,
    at: Instant,
    travelled: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Idle,
    Touching(Touching),
    Dragging { id: i64 },
    Scrolling(Scrolling),
    Lifting,
}

#[derive(Debug)]
pub struct Gestures {
    gesture: Gesture,
    buttons: u32,
    spot: Option<Spot>,
}

impl Default for Gestures {
    fn default() -> Self {
        Gestures {
            gesture: Gesture::Idle,
            buttons: 0,
            spot: None,
        }
    }
}

impl Gestures {
    pub fn act(&mut self, input: Input, now: Instant) -> Vec<Act> {
        let acts = self.acts(input, now);
        self.placed(acts)
    }

    pub fn stop(&mut self) -> Vec<Act> {
        let mut acts = Vec::new();
        if matches!(self.gesture, Gesture::Dragging { .. }) {
            acts.push(Act::Release(Button::Left));
        }
        self.press_buttons(0, &mut acts);
        acts.dedup();
        self.gesture = Gesture::Idle;
        self.placed(acts)
    }

    fn placed(&mut self, acts: Vec<Act>) -> Vec<Act> {
        let mut placed = Vec::with_capacity(acts.len() + 1);
        let mut moved = false;
        for act in acts {
            match act {
                Act::Move(spot) => {
                    self.spot = Some(spot);
                    moved = true;
                }
                _ if moved => {}
                _ => {
                    if let Some(spot) = self.spot {
                        placed.push(Act::Move(spot));
                    }
                    moved = true;
                }
            }
            placed.push(act);
        }
        placed
    }

    fn acts(&mut self, input: Input, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Some(contacts) = input.touch {
            if input.cancel {
                self.cancel(&mut acts);
            } else {
                self.touched(contacts, input.tool, now, &mut acts);
            }
        }
        if let Some(spot) = input.pointer {
            acts.push(Act::Move(spot.clamped()));
            self.press_buttons(input.buttons, &mut acts);
        }
        if let Some(wheel) = input.wheel {
            acts.push(Act::Wheel {
                dx: wheel.dx,
                dy: -wheel.dy,
            });
        }
        acts
    }

    fn cancel(&mut self, acts: &mut Vec<Act>) {
        if matches!(self.gesture, Gesture::Dragging { .. }) {
            acts.push(Act::Release(Button::Left));
        }
        self.gesture = Gesture::Idle;
    }

    fn touched(
        &mut self,
        mut contacts: Vec<Contact>,
        tool: Tool,
        now: Instant,
        acts: &mut Vec<Act>,
    ) {
        contacts.sort_by_key(|contact| contact.id);
        self.gesture = match self.gesture {
            Gesture::Idle => started(&contacts, tool, now, acts),
            Gesture::Touching(touch) => touching(&contacts, touch, now, acts),
            Gesture::Dragging { id } => dragging(&contacts, id, acts),
            Gesture::Scrolling(scroll) => scrolling(&contacts, scroll, now, acts),
            Gesture::Lifting if contacts.is_empty() => Gesture::Idle,
            Gesture::Lifting => Gesture::Lifting,
        };
    }

    fn press_buttons(&mut self, buttons: u32, acts: &mut Vec<Act>) {
        for (mask, button) in [
            (PRIMARY, Button::Left),
            (SECONDARY, Button::Right),
            (TERTIARY, Button::Middle),
        ] {
            let was = self.buttons & mask != 0;
            let is = buttons & mask != 0;
            if is && !was {
                acts.push(Act::Press(button));
            } else if was && !is {
                acts.push(Act::Release(button));
            }
        }
        self.buttons = buttons;
    }
}

fn pair_midpoint(contacts: &[Contact]) -> Option<Spot> {
    match contacts {
        [first, second, ..] => Some(first.spot().midpoint(second.spot())),
        _ => None,
    }
}

fn started(contacts: &[Contact], tool: Tool, now: Instant, acts: &mut Vec<Act>) -> Gesture {
    if let Some(middle) = pair_midpoint(contacts) {
        return Gesture::Scrolling(Scrolling {
            last: middle,
            first: contacts[0].spot(),
            at: now,
            travelled: 0.0,
        });
    }
    let Some(&contact) = contacts.first() else {
        return Gesture::Idle;
    };
    acts.push(Act::Move(contact.spot()));
    if tool == Tool::Stylus {
        acts.push(Act::Press(Button::Left));
        return Gesture::Dragging { id: contact.id };
    }
    Gesture::Touching(Touching {
        id: contact.id,
        down: contact.spot(),
        at: now,
    })
}

fn lifted(contacts: &[Contact]) -> Gesture {
    if contacts.is_empty() {
        Gesture::Idle
    } else {
        Gesture::Lifting
    }
}

fn touching(contacts: &[Contact], touch: Touching, now: Instant, acts: &mut Vec<Act>) -> Gesture {
    if let Some(middle) = pair_midpoint(contacts) {
        return Gesture::Scrolling(Scrolling {
            last: middle,
            first: touch.down,
            at: touch.at,
            travelled: 0.0,
        });
    }
    let Some(contact) = contacts.iter().find(|contact| contact.id == touch.id) else {
        acts.extend([Act::Press(Button::Left), Act::Release(Button::Left)]);
        return lifted(contacts);
    };
    let moved = contact.spot().distance(touch.down) > TAP_SLOP;
    if !moved && now.duration_since(touch.at) < PRESS_AFTER {
        return Gesture::Touching(touch);
    }
    acts.extend([Act::Press(Button::Left), Act::Move(contact.spot())]);
    Gesture::Dragging { id: touch.id }
}

fn dragging(contacts: &[Contact], id: i64, acts: &mut Vec<Act>) -> Gesture {
    if let Some(contact) = contacts.iter().find(|contact| contact.id == id) {
        acts.push(Act::Move(contact.spot()));
        return Gesture::Dragging { id };
    }
    acts.push(Act::Release(Button::Left));
    lifted(contacts)
}

fn scrolling(
    contacts: &[Contact],
    scroll: Scrolling,
    now: Instant,
    acts: &mut Vec<Act>,
) -> Gesture {
    if let Some(middle) = pair_midpoint(contacts) {
        let (dx, dy) = (middle.x - scroll.last.x, middle.y - scroll.last.y);
        if dx != 0.0 || dy != 0.0 {
            acts.extend([Act::Move(middle), Act::Scroll { dx: -dx, dy: -dy }]);
        }
        return Gesture::Scrolling(Scrolling {
            last: middle,
            travelled: scroll.travelled + dx.hypot(dy),
            ..scroll
        });
    }
    let tapped = scroll.travelled <= TAP_SLOP && now.duration_since(scroll.at) < TWO_FINGER_TAP;
    if contacts.is_empty() && tapped {
        acts.extend([
            Act::Move(scroll.first),
            Act::Press(Button::Right),
            Act::Release(Button::Right),
        ]);
    }
    lifted(contacts)
}

#[cfg(test)]
mod tests;
