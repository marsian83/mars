use std::str;

use tokio::io::BufReader;
use tokio::net::UnixStream;

use super::drag::DragEvent;
use super::pinch::PinchEvent;
use super::plugins;
use super::swipe::SwipeEvent;
use crate::modules::launch::WindowEvent;
use crate::util::lines::read_line;

const LAYOUT_EVENTS: &[&str] = &[
    "workspace",
    "workspacev2",
    "focusedmon",
    "focusedmonv2",
    "createworkspace",
    "createworkspacev2",
    "destroyworkspace",
    "destroyworkspacev2",
    "moveworkspace",
    "moveworkspacev2",
    "renameworkspace",
    "openwindow",
    "closewindow",
    "movewindow",
    "movewindowv2",
    "monitoradded",
    "monitoraddedv2",
    "monitorremoved",
    "monitorremovedv2",
    CONFIG_RELOADED,
];

const CONFIG_RELOADED: &str = "configreloaded";

const ACTIVE_WINDOW_EVENTS: &[&str] = &[
    "activewindow",
    "activewindowv2",
    "fullscreen",
    "windowtitle",
    "windowtitlev2",
    "closewindow",
    "openwindow",
    "workspace",
    "workspacev2",
    "focusedmon",
    "focusedmonv2",
];

const OPAQUE_TOGGLED: &[u8] = b"custom>>mars-opaque";

#[derive(Debug, Clone, Default)]
pub(super) struct Changed {
    pub(super) layout: bool,
    pub(super) active_window: bool,
    pub(super) drag_started: Option<DragEvent>,
    pub(super) drag_moved: Option<DragEvent>,
    pub(super) drag_ended: bool,
    pub(super) pinch_events: Vec<PinchEvent>,
    pub(super) swipe_events: Vec<SwipeEvent>,
    pub(super) window_events: Vec<WindowEvent>,
    pub(super) config_loads: usize,
    pub(super) status_changes: usize,
}

impl Changed {
    pub(super) const EVERYTHING: Changed = Changed {
        layout: true,
        active_window: true,
        drag_started: None,
        drag_moved: None,
        drag_ended: true,
        pinch_events: Vec::new(),
        swipe_events: Vec::new(),
        window_events: Vec::new(),
        config_loads: 1,
        status_changes: 0,
    };

    fn add_event(&mut self, line: &[u8]) {
        let name = line.split(|&b| b == b'>').next().unwrap_or_default();
        let name = str::from_utf8(name).unwrap_or("");
        self.layout |= LAYOUT_EVENTS.contains(&name);
        self.config_loads += usize::from(name == CONFIG_RELOADED);
        self.status_changes += usize::from(name == plugins::STATUS_CHANGED);
        self.active_window |=
            ACTIVE_WINDOW_EVENTS.contains(&name) || line.trim_ascii_end() == OPAQUE_TOGGLED;
        if let Some(event) = WindowEvent::heard(line) {
            self.layout |= event.changes_slots();
            self.window_events.push(event);
        }
        match DragEvent::heard(line) {
            Some(DragEvent::Ended) => self.drag_ended = true,
            Some(moved @ DragEvent::Moved(_)) => self.drag_moved = Some(moved),
            Some(started) => {
                (self.drag_started, self.drag_moved, self.drag_ended) =
                    (Some(started), None, false);
            }
            None => {}
        }
        if let Some(event) = PinchEvent::heard(line) {
            self.pinch_events.push(event);
        }
        if let Some(event) = SwipeEvent::heard(line) {
            if self
                .swipe_events
                .last()
                .is_some_and(|last| event.replaces(last))
            {
                self.swipe_events.pop();
            }
            self.swipe_events.push(event);
        }
    }
}

pub(super) async fn take_arrived_events(
    events: &mut BufReader<UnixStream>,
    line: &mut Vec<u8>,
) -> Changed {
    let mut changed = Changed::default();
    loop {
        changed.add_event(line);
        line.clear();
        let whole_line_waiting = events.buffer().contains(&b'\n');
        if !whole_line_waiting || !matches!(read_line(events, line).await, Ok(true)) {
            return changed;
        }
    }
}
