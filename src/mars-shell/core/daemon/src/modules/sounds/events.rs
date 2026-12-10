use std::fmt;
use std::str::FromStr;

use serde_json::{Value, json};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ByDefault {
    FromTheTheme,
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Group {
    Notifications,
    System,
}

impl Group {
    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Group::Notifications => "notifications",
            Group::System => "system",
        }
    }
}

#[derive(Debug, Error)]
#[error("group: \"notifications\" or \"system\"")]
pub(super) struct UnknownGroup;

impl FromStr for Group {
    type Err = UnknownGroup;

    fn from_str(word: &str) -> Result<Group, UnknownGroup> {
        match word {
            "notifications" => Ok(Group::Notifications),
            "system" => Ok(Group::System),
            _ => Err(UnknownGroup),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EventKind {
    Alert,
    Typing,
}

impl EventKind {
    fn as_str(self) -> &'static str {
        match self {
            EventKind::Alert => "alert",
            EventKind::Typing => "typing",
        }
    }
}

struct EventRow {
    id: &'static str,
    label: &'static str,
    group: Group,
    by_default: ByDefault,
    kind: EventKind,
}

const fn row(
    id: &'static str,
    label: &'static str,
    group: Group,
    by_default: ByDefault,
    kind: EventKind,
) -> EventRow {
    EventRow {
        id,
        label,
        group,
        by_default,
        kind,
    }
}

const EVENTS: [EventRow; 17] = [
    row(
        "message",
        "Notification",
        Group::Notifications,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "message-new-instant",
        "Message",
        Group::Notifications,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "dialog-warning",
        "Urgent",
        Group::Notifications,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "phone-incoming-call",
        "Call",
        Group::Notifications,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "alarm-clock-elapsed",
        "Timer",
        Group::Notifications,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "audio-volume-change",
        "Volume",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "screen-capture",
        "Screenshot",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "power-plug",
        "Plugged in",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "power-unplug",
        "Unplugged",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "battery-low",
        "Low battery",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "device-added",
        "Connected",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "device-removed",
        "Removed",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "complete",
        "Done",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "bell",
        "Bell",
        Group::System,
        ByDefault::FromTheTheme,
        EventKind::Alert,
    ),
    row(
        "desktop-login",
        "Login",
        Group::System,
        ByDefault::Silent,
        EventKind::Alert,
    ),
    row(
        "x-mars-key",
        "Keys",
        Group::System,
        ByDefault::Silent,
        EventKind::Typing,
    ),
    row(
        "x-mars-click",
        "Clicks",
        Group::System,
        ByDefault::Silent,
        EventKind::Typing,
    ),
];

const STAND_INS: [(&str, &str); 1] = [("battery-low", "dialog-warning")];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct EventId(usize);

pub(super) const LOGIN: &str = "desktop-login";
pub(super) const KEY_PRESS: &str = "x-mars-key";
pub(super) const POINTER_CLICK: &str = "x-mars-click";
pub(super) const DEVICE_ADDED: &str = "device-added";
pub(super) const DEVICE_REMOVED: &str = "device-removed";

impl EventId {
    #[must_use]
    pub(super) fn known(id: &str) -> Option<EventId> {
        EVENTS.iter().position(|event| event.id == id).map(EventId)
    }

    #[must_use]
    pub(super) fn named(id: &'static str) -> EventId {
        EventId::known(id).expect("the names the module plays itself are in the event table")
    }

    pub(super) fn all() -> impl Iterator<Item = EventId> {
        (0..EVENTS.len()).map(EventId)
    }

    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        EVENTS[self.0].id
    }

    #[must_use]
    pub(super) fn group(self) -> Group {
        EVENTS[self.0].group
    }

    #[must_use]
    pub(super) fn by_default(self) -> ByDefault {
        EVENTS[self.0].by_default
    }

    #[must_use]
    pub(super) fn json(self) -> Value {
        let event = &EVENTS[self.0];
        json!({
            "id": event.id,
            "label": event.label,
            "kind": event.kind.as_str(),
            "follows_theme": event.by_default == ByDefault::FromTheTheme,
        })
    }

    #[must_use]
    pub(super) fn stand_in(self) -> Option<EventId> {
        STAND_INS
            .iter()
            .find(|(event, _)| *event == self.as_str())
            .and_then(|(_, stand_in)| EventId::known(stand_in))
    }
}

impl fmt::Display for EventId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[must_use]
pub fn is_event(id: &str) -> bool {
    EventId::known(id).is_some()
}
