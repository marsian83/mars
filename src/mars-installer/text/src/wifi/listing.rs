use std::collections::HashMap;

use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;
use zbus::zvariant::Value;

pub(super) const STATION: &str = "net.connman.iwd.Station";
pub(super) const NETWORK: &str = "net.connman.iwd.Network";
pub(super) const DEVICE: &str = "net.connman.iwd.Device";
const CONNECTED: &str = "connected";
const OPEN: &str = "open";
const JOINABLE: [&str; 2] = [OPEN, "psk"];
const BAR_FLOORS: [i16; 4] = [-6000, -6700, -7400, -8100];

type Properties = HashMap<String, OwnedValue>;
pub(super) type Objects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Network {
    pub(crate) ssid: String,
    pub(crate) secure: bool,
    pub(crate) bars: usize,
    pub(crate) connected: bool,
}

pub(super) struct Station {
    pub(super) path: String,
    pub(super) scanning: bool,
    pub(super) connected: Option<String>,
}

pub(super) struct Seen {
    path: String,
    name: String,
    kind: String,
    connected: bool,
    strength: i16,
}

pub(super) struct Found {
    pub(super) path: String,
    pub(super) network: Network,
}

#[must_use]
pub(super) fn station_of(objects: &Objects) -> Option<Station> {
    objects
        .iter()
        .filter_map(|(path, interfaces)| Some((path.as_str(), interfaces.get(STATION)?)))
        .min_by_key(|&(path, _)| path)
        .map(|(path, station)| Station {
            path: path.to_owned(),
            scanning: station.get("Scanning").and_then(flag).unwrap_or(false),
            connected: connected_network(station),
        })
}

#[must_use]
pub(super) fn unpowered(objects: &Objects) -> Vec<String> {
    objects
        .iter()
        .filter(|(_, interfaces)| {
            interfaces
                .get(DEVICE)
                .and_then(|device| device.get("Powered"))
                .and_then(flag)
                == Some(false)
        })
        .map(|(path, _)| path.to_string())
        .collect()
}

#[must_use]
pub(super) fn seen_of(
    objects: &Objects,
    station: &Station,
    ordered: Vec<(OwnedObjectPath, i16)>,
) -> Vec<Seen> {
    ordered
        .into_iter()
        .filter_map(|(path, strength)| {
            let network = objects.get(&path)?.get(NETWORK)?;
            let path = path.to_string();
            Some(Seen {
                name: text(network.get("Name")?)?,
                kind: text(network.get("Type")?)?,
                connected: station.connected.as_ref() == Some(&path),
                strength,
                path,
            })
        })
        .collect()
}

#[must_use]
pub(super) fn found_of(seen: Vec<Seen>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for seen in seen {
        if seen.name.is_empty() || !JOINABLE.contains(&seen.kind.as_str()) {
            continue;
        }
        let network = Network {
            secure: seen.kind != OPEN,
            bars: bars_of(seen.strength),
            connected: seen.connected,
            ssid: seen.name,
        };
        let next = Found {
            path: seen.path,
            network,
        };
        match found
            .iter_mut()
            .find(|known| known.network.ssid == next.network.ssid)
        {
            Some(known) if next.network.connected => *known = next,
            Some(_) => {}
            None => found.push(next),
        }
    }
    found
}

fn bars_of(strength: i16) -> usize {
    BAR_FLOORS
        .iter()
        .filter(|&&floor| strength >= floor)
        .count()
}

fn connected_network(station: &Properties) -> Option<String> {
    if text(station.get("State")?)? != CONNECTED {
        return None;
    }
    text(station.get("ConnectedNetwork")?)
}

fn text(value: &OwnedValue) -> Option<String> {
    match &**value {
        Value::Str(text) => Some(text.as_str().to_owned()),
        Value::ObjectPath(path) => Some(path.as_str().to_owned()),
        _ => None,
    }
}

fn flag(value: &OwnedValue) -> Option<bool> {
    match **value {
        Value::Bool(on) => Some(on),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(name: &str, kind: &str, connected: bool, strength: i16) -> Seen {
        Seen {
            path: format!("/net/connman/iwd/0/3/{name}_{kind}"),
            name: name.to_owned(),
            kind: kind.to_owned(),
            connected,
            strength,
        }
    }

    fn network(ssid: &str, secure: bool, bars: usize, connected: bool) -> Network {
        Network {
            ssid: ssid.to_owned(),
            secure,
            bars,
            connected,
        }
    }

    #[test]
    fn joinable_networks_are_listed_once_each_in_order() {
        let found = found_of(vec![
            seen("Cafe", OPEN, false, -5500),
            seen("Home", "psk", false, -7000),
            seen("Home", OPEN, true, -8000),
            seen("Office", "8021x", false, -4000),
            seen("Old", "wep", false, -4000),
            seen("", "psk", false, -4000),
            seen("Lab", "psk", false, -9000),
        ]);
        let networks: Vec<Network> = found.into_iter().map(|found| found.network).collect();
        assert_eq!(
            networks,
            [
                network("Cafe", false, 4, false),
                network("Home", false, 1, true),
                network("Lab", true, 0, false),
            ]
        );
    }

    #[test]
    fn a_network_keeps_the_path_iwd_joins_it_by() {
        let found = found_of(vec![seen("Home", "psk", false, -6000)]);
        assert_eq!(found[0].path, "/net/connman/iwd/0/3/Home_psk");
    }

    #[test]
    fn bars_follow_the_signal_in_hundredths_of_a_dbm() {
        assert_eq!(bars_of(0), 4);
        assert_eq!(bars_of(-6000), 4);
        assert_eq!(bars_of(-6050), 3);
        assert_eq!(bars_of(-7400), 2);
        assert_eq!(bars_of(-8100), 1);
        assert_eq!(bars_of(-8101), 0);
    }
}
