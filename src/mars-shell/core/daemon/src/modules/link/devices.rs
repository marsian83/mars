use serde_json::{Value, json};

use super::look::Look;

pub type Row = (String, String, String, String, bool, bool, u64);

const UNNAMED: &str = "Unnamed device";
const NEVER_LINKED: u64 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    NotLinked,
    Cable,
    Wifi,
    WifiDirect,
    Bluetooth,
}

impl Link {
    #[must_use]
    pub fn named(word: &str) -> Link {
        match word {
            "" => Link::NotLinked,
            "cable" => Link::Cable,
            "wifi_direct" => Link::WifiDirect,
            "bluetooth" => Link::Bluetooth,
            _ => Link::Wifi,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Link::NotLinked => "",
            Link::Cable => "cable",
            Link::Wifi => "wifi",
            Link::WifiDirect => "wifi_direct",
            Link::Bluetooth => "bluetooth",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Ring {
    #[default]
    Unable,
    Ready,
    Ringing,
}

impl Ring {
    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Ring::Unable => "",
            Ring::Ready => "ready",
            Ring::Ringing => "ringing",
        }
    }
}

pub(super) fn show_rings(devices: &mut [Device], rings: &[(String, bool)]) {
    for device in devices {
        device.ring = match rings.iter().find(|(key, _)| *key == device.key) {
            None => Ring::Unable,
            Some((_, false)) => Ring::Ready,
            Some((_, true)) => Ring::Ringing,
        };
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Device {
    pub key: String,
    pub name: String,
    pub look: Look,
    ring: Ring,
    link: Link,
    opens_links: bool,
    shows_notifications: bool,
    last_linked: Option<u64>,
}

impl Device {
    fn from_row(
        (key, name, link, _last_address, opens_links, shows_notifications, last_linked): Row,
    ) -> Device {
        let name = match name.trim() {
            "" => UNNAMED.to_string(),
            trimmed => trimmed.to_string(),
        };
        Device {
            key,
            name,
            look: Look::Idle,
            ring: Ring::Unable,
            link: Link::named(&link),
            opens_links,
            shows_notifications,
            last_linked: (last_linked != NEVER_LINKED).then_some(last_linked),
        }
    }

    pub(super) fn is_linked(&self) -> bool {
        self.link != Link::NotLinked
    }

    pub(super) fn json(&self) -> Value {
        json!({
            "key": self.key,
            "name": self.name,
            "link": self.link.as_str(),
            "look": self.look.as_str(),
            "ring": self.ring.as_str(),
            "opens_links": self.opens_links,
            "notifications": self.shows_notifications,
            "seen": self.last_linked,
        })
    }
}

pub(super) fn listed(rows: Vec<Row>) -> Vec<Device> {
    let mut devices: Vec<Device> = rows.into_iter().rev().map(Device::from_row).collect();
    devices.sort_by_key(|device| !device.is_linked());
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKED_AT: u64 = 1_800_000_000;

    fn row(key: &str, name: &str, link: &str) -> Row {
        (
            key.into(),
            name.into(),
            link.into(),
            "192.0.2.7".into(),
            true,
            false,
            if link.is_empty() { 0 } else { LINKED_AT },
        )
    }

    #[test]
    fn linked_devices_come_first_and_the_newest_pair_first_among_them() {
        let devices = listed(vec![
            row("c", "Pad", "wifi_direct"),
            row("b", "Phone", "wifi"),
            row("d", "Tablet", ""),
            row("a", "phone", "cable"),
        ]);
        let shown: Vec<Value> = devices.iter().map(Device::json).collect();
        assert_eq!(
            shown,
            vec![
                json!({"key": "a", "name": "phone", "link": "cable", "look": "", "ring": "", "opens_links": true, "notifications": false, "seen": LINKED_AT}),
                json!({"key": "b", "name": "Phone", "link": "wifi", "look": "", "ring": "", "opens_links": true, "notifications": false, "seen": LINKED_AT}),
                json!({"key": "c", "name": "Pad", "link": "wifi_direct", "look": "", "ring": "", "opens_links": true, "notifications": false, "seen": LINKED_AT}),
                json!({"key": "d", "name": "Tablet", "link": "", "look": "", "ring": "", "opens_links": true, "notifications": false, "seen": null}),
            ]
        );
    }

    #[test]
    fn only_a_device_with_a_link_is_linked() {
        let devices = listed(vec![row("a", "A", ""), row("b", "B", "wifi")]);
        assert_eq!(
            devices.iter().map(Device::is_linked).collect::<Vec<_>>(),
            [true, false]
        );
    }

    #[test]
    fn a_way_not_known_yet_counts_as_wifi_and_a_blank_name_is_unnamed() {
        let devices = listed(vec![row("a", "  ", "radio")]);
        assert_eq!(
            devices[0].json(),
            json!({"key": "a", "name": UNNAMED, "link": "wifi", "look": "", "ring": "", "opens_links": true, "notifications": false, "seen": LINKED_AT})
        );
    }

    #[test]
    fn a_device_can_ring_only_when_the_service_lists_it() {
        let mut devices = listed(vec![
            row("a", "A", "wifi"),
            row("b", "B", "wifi"),
            row("c", "C", ""),
        ]);
        show_rings(&mut devices, &[("a".into(), true), ("b".into(), false)]);
        let rings: Vec<Value> = devices.iter().map(|d| d.json()["ring"].clone()).collect();
        assert_eq!(rings, ["ready", "ringing", ""]);
    }

    #[test]
    fn every_link_names_itself_the_way_it_is_read() {
        for link in [Link::NotLinked, Link::Cable, Link::Wifi, Link::WifiDirect] {
            assert_eq!(Link::named(link.as_str()), link);
        }
    }
}
