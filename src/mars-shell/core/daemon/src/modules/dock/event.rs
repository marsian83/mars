use std::time::Duration;

use tokio::io::BufReader;
use tokio::sync::mpsc::UnboundedSender;

use super::minimized::address_of_hex;
use crate::modules::hypr::socket;
use crate::util::lines::read_line;
use crate::util::send_if_listening;

const RECONNECT_AFTER: Duration = Duration::from_secs(2);
const EVENT_SEPARATOR: &str = ">>";
const PLUGIN_EVENT: &str = "marsfloat";
const MINIMIZED: &str = "minimized,";
const FIELDS_APART: char = ',';
const NOW_MINIMIZED: &str = "1";
const NOW_BACK: &str = "0";
const CLOSED: &str = "closewindow";
const RELOADED: &str = "configreloaded";
const PLACE_EVENTS: &[&str] = &[
    "workspace",
    "workspacev2",
    "focusedmon",
    "focusedmonv2",
    "moveworkspace",
    "moveworkspacev2",
    "renameworkspace",
    "monitoradded",
    "monitoraddedv2",
    "monitorremoved",
    "monitorremovedv2",
];
const WINDOW_EVENTS: &[&str] = &[
    "openwindow",
    "movewindow",
    "movewindowv2",
    "windowtitle",
    "windowtitlev2",
    "activewindow",
    "activewindowv2",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DockEvent {
    Connected,
    Reloaded,
    PlaceChanged,
    WindowsChanged,
    Closed(String),
    Minimized { address: String, minimized: bool },
}

#[must_use]
pub(super) fn event_of(line: &str) -> Option<DockEvent> {
    let (name, data) = line.split_once(EVENT_SEPARATOR)?;
    match name {
        PLUGIN_EVENT => minimized_event(data),
        CLOSED => address_of_hex(data).map(DockEvent::Closed),
        RELOADED => Some(DockEvent::Reloaded),
        _ if PLACE_EVENTS.contains(&name) => Some(DockEvent::PlaceChanged),
        _ if WINDOW_EVENTS.contains(&name) => Some(DockEvent::WindowsChanged),
        _ => None,
    }
}

fn minimized_event(data: &str) -> Option<DockEvent> {
    let (hex, state) = data.strip_prefix(MINIMIZED)?.split_once(FIELDS_APART)?;
    let minimized = match state {
        NOW_MINIMIZED => true,
        NOW_BACK => false,
        _ => return None,
    };
    Some(DockEvent::Minimized {
        address: address_of_hex(hex)?,
        minimized,
    })
}

pub(super) async fn watch(events: UnboundedSender<DockEvent>) {
    loop {
        if let Ok(stream) = socket::events().await {
            send_if_listening(&events, DockEvent::Connected);
            let mut reader = BufReader::new(stream);
            let mut line = Vec::new();
            while matches!(read_line(&mut reader, &mut line).await, Ok(true)) {
                if let Some(event) = event_of(&String::from_utf8_lossy(&line)) {
                    send_if_listening(&events, event);
                }
                line.clear();
            }
        }
        tokio::time::sleep(RECONNECT_AFTER).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugins_minimize_lines_name_the_window_as_hyprland_lists_it() {
        assert_eq!(
            event_of("marsfloat>>minimized,55d0c1a0,1"),
            Some(DockEvent::Minimized {
                address: "0x55d0c1a0".into(),
                minimized: true
            })
        );
        assert_eq!(
            event_of("marsfloat>>minimized,55d0c1a0,0"),
            Some(DockEvent::Minimized {
                address: "0x55d0c1a0".into(),
                minimized: false
            })
        );
        assert_eq!(event_of("marsfloat>>minimized,55d0c1a0,2"), None);
        assert_eq!(event_of("marsfloat>>minimized,zz,1"), None);
        assert_eq!(event_of("marsfloat>>something,else"), None);
    }

    #[test]
    fn hyprland_lines_say_whether_the_desk_or_its_windows_changed() {
        assert_eq!(
            event_of("closewindow>>55d0c1a0"),
            Some(DockEvent::Closed("0x55d0c1a0".into()))
        );
        assert_eq!(event_of("configreloaded>>"), Some(DockEvent::Reloaded));
        assert_eq!(event_of("workspacev2>>3,3"), Some(DockEvent::PlaceChanged));
        assert_eq!(
            event_of("focusedmonv2>>eDP-1,3"),
            Some(DockEvent::PlaceChanged)
        );
        assert_eq!(
            event_of("windowtitlev2>>55d0c1a0,a, title"),
            Some(DockEvent::WindowsChanged)
        );
        assert_eq!(
            event_of("activewindowv2>>55d0c1a0"),
            Some(DockEvent::WindowsChanged)
        );
        assert_eq!(event_of("submap>>resize"), None);
        assert_eq!(event_of("no separator"), None);
    }
}
