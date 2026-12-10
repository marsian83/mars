use serde_json::{Value, json};

use super::look::Look;

pub type Row = (String, String, String, String, bool);

const UNNAMED: &str = "Unnamed device";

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Device {
    pub key: String,
    pub name: String,
    pub look: Look,
    link: Link,
    opens_links: bool,
}

impl Device {
    fn from_row((key, name, link, _last_address, opens_links): Row) -> Device {
        let name = match name.trim() {
            "" => UNNAMED.to_string(),
            trimmed => trimmed.to_string(),
        };
        Device {
            key,
            name,
            look: Look::Idle,
            link: Link::named(&link),
            opens_links,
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
            "opens_links": self.opens_links,
        })
    }
}

pub(super) fn listed(rows: Vec<Row>) -> Vec<Device> {
    rows.into_iter().rev().map(Device::from_row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, name: &str, link: &str) -> Row {
        (
            key.into(),
            name.into(),
            link.into(),
            "192.0.2.7".into(),
            true,
        )
    }

    #[test]
    fn a_device_is_its_key_name_and_link_and_the_newest_pair_comes_first() {
        let devices = listed(vec![
            row("d", "Tablet", ""),
            row("c", "Pad", "wifi_direct"),
            row("b", "Phone", "wifi"),
            row("a", "phone", "cable"),
        ]);
        let shown: Vec<Value> = devices.iter().map(Device::json).collect();
        assert_eq!(
            shown,
            vec![
                json!({"key": "a", "name": "phone", "link": "cable", "look": "", "opens_links": true}),
                json!({"key": "b", "name": "Phone", "link": "wifi", "look": "", "opens_links": true}),
                json!({"key": "c", "name": "Pad", "link": "wifi_direct", "look": "", "opens_links": true}),
                json!({"key": "d", "name": "Tablet", "link": "", "look": "", "opens_links": true}),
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
            json!({"key": "a", "name": UNNAMED, "link": "wifi", "look": "", "opens_links": true})
        );
    }

    #[test]
    fn every_link_names_itself_the_way_it_is_read() {
        for link in [Link::NotLinked, Link::Cable, Link::Wifi, Link::WifiDirect] {
            assert_eq!(Link::named(link.as_str()), link);
        }
    }
}
