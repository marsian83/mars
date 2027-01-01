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
const AIM_CALLED_OFF: &str = "aim,off";
const FIELDS_APART: char = ',';
const NOW_MINIMIZED: &str = "1";
const NOW_BACK: &str = "0";
const CLOSED: &str = "closewindow";
const RELOADED: &str = "configreloaded";
const TITLED: &str = "windowtitlev2";
const PLACE_EVENTS: &[&str] = &[
    "workspacev2",
    "focusedmonv2",
    "moveworkspacev2",
    "renameworkspace",
    "monitoraddedv2",
    "monitorremovedv2",
];
const FOCUSED: &str = "activewindowv2";
const ASKS_FOR_ATTENTION: &str = "urgent";
const WINDOW_EVENTS: &[&str] = &["openwindow", "movewindowv2"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DockEvent {
    Connected,
    Reloaded,
    PlaceChanged,
    WindowsChanged,
    Closed(String),
    Focused(String),
    Waiting(String),
    Titled { address: String, title: String },
    Minimized { address: String, minimized: bool },
    DragCalledOff,
}

#[must_use]
pub(super) fn event_of(line: &str) -> Option<DockEvent> {
    let (name, data) = line.split_once(EVENT_SEPARATOR)?;
    match name {
        PLUGIN_EVENT if data == AIM_CALLED_OFF => Some(DockEvent::DragCalledOff),
        PLUGIN_EVENT => minimized_event(data),
        CLOSED => address_of_hex(data).map(DockEvent::Closed),
        FOCUSED => Some(address_of_hex(data).map_or(DockEvent::WindowsChanged, DockEvent::Focused)),
        ASKS_FOR_ATTENTION => address_of_hex(data).map(DockEvent::Waiting),
        RELOADED => Some(DockEvent::Reloaded),
        TITLED => titled_event(data),
        _ if PLACE_EVENTS.contains(&name) => Some(DockEvent::PlaceChanged),
        _ if WINDOW_EVENTS.contains(&name) => Some(DockEvent::WindowsChanged),
        _ => None,
    }
}

fn titled_event(data: &str) -> Option<DockEvent> {
    let (hex, title) = data.split_once(FIELDS_APART)?;
    Some(DockEvent::Titled {
        address: address_of_hex(hex)?,
        title: title.to_string(),
    })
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
    follow(events, DockEvent::Connected, event_of).await;
}

pub(crate) async fn follow<Heard: Clone>(
    events: UnboundedSender<Heard>,
    connected: Heard,
    heard: fn(&str) -> Option<Heard>,
) {
    loop {
        if let Ok(stream) = socket::events().await {
            send_if_listening(&events, connected.clone());
            let mut reader = BufReader::new(stream);
            let mut line = Vec::new();
            while matches!(read_line(&mut reader, &mut line).await, Ok(true)) {
                if let Some(event) = heard(&String::from_utf8_lossy(&line)) {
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
        assert_eq!(
            event_of("marsfloat>>aim,off"),
            Some(DockEvent::DragCalledOff)
        );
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
            Some(DockEvent::Titled {
                address: "0x55d0c1a0".into(),
                title: "a, title".into()
            })
        );
        assert_eq!(
            event_of("activewindowv2>>55d0c1a0"),
            Some(DockEvent::Focused("0x55d0c1a0".into()))
        );
        assert_eq!(
            event_of("activewindowv2>>"),
            Some(DockEvent::WindowsChanged)
        );
        assert_eq!(
            event_of("urgent>>55d0c1a0"),
            Some(DockEvent::Waiting("0x55d0c1a0".into()))
        );
        assert_eq!(event_of("submap>>resize"), None);
    }

    #[test]
    fn hyprland_posts_each_change_twice_and_only_the_v2_line_is_heard() {
        for v1 in [
            "workspace>>3",
            "focusedmon>>eDP-1,3",
            "activewindow>>zen,title",
            "windowtitle>>55d0c1a0",
            "movewindow>>55d0c1a0,3",
            "moveworkspace>>3,eDP-1",
            "monitoradded>>eDP-1",
            "monitorremoved>>eDP-1",
        ] {
            assert_eq!(event_of(v1), None, "{v1}");
        }
        assert_eq!(
            event_of("movewindowv2>>55d0c1a0,3,3"),
            Some(DockEvent::WindowsChanged)
        );
        assert_eq!(event_of("windowtitlev2>>zz,a"), None);
        assert_eq!(event_of("no separator"), None);
    }
}
