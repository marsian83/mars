use std::collections::HashMap;

use serde_json::{Map, Value, json};

use super::read::DEFAULT_IFNAME;
use crate::modules::wifi::uplink::Uplink;

use super::*;

#[test]
fn a_cable_carrying_traffic_shows_in_the_bar_while_wifi_keeps_its_own_kind() {
    let on_cable = bar(None, false, &HashMap::new(), Uplink::Cable);
    let off_cable = bar(None, false, &HashMap::new(), Uplink::Other);
    assert_eq!(on_cable["kind"], off_cable["kind"]);
    assert_eq!(on_cable["tooltip"], "Ethernet");
    assert_ne!(on_cable["glyph"], off_cable["glyph"]);
}

fn joined_to_home() -> Read {
    let home = "/net/connman/iwd/0/3/686f6d65_psk";
    Read {
        state: "connected".into(),
        device: Some("/net/connman/iwd/0/3".into()),
        adapter: None,
        adapter_on: true,
        ifname: DEFAULT_IFNAME.into(),
        scanning: false,
        connected: Some(home.into()),
        networks: vec![Net {
            path: home.into(),
            name: "Home".into(),
            kind: "psk".into(),
            known: None,
            dbm: None,
            connected: true,
        }],
        known: Vec::new(),
    }
}

#[test]
fn live_servers_are_plain_addresses_while_the_shown_line_stays_as_read() {
    let info: Map<String, Value> = serde_json::from_value(json!({
        "dns": "1.1.1.1#cloudflare-dns.com, fe80::1%3",
        "dns_servers": ["1.1.1.1#cloudflare-dns.com", "fe80::1%3", "fe80::2%wlan0#dns.home",
                        "9.9.9.9"],
    }))
    .unwrap();
    let shown = link(&joined_to_home(), None, &info);
    assert_eq!(
        shown["live"]["servers"],
        json!(["1.1.1.1", "fe80::1", "fe80::2", "9.9.9.9"])
    );
    assert_eq!(shown["dns"], "1.1.1.1#cloudflare-dns.com, fe80::1%3");
}

#[test]
fn the_hotspot_outranks_a_cable_in_the_bar() {
    let sharing = bar(None, true, &HashMap::new(), Uplink::Cable);
    assert_eq!(sharing["tooltip"], "Personal Hotspot is on");
}
