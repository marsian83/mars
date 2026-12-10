use std::mem;

const FIELDS: usize = 4;
const BARS_MOST: u32 = 4;
const SIGNAL_MOST: u32 = 100;
const IN_USE: &str = "*";
const NO_SECURITY: &str = "--";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Network {
    pub(crate) ssid: String,
    pub(crate) secure: bool,
    pub(crate) bars: u32,
    pub(crate) connected: bool,
}

#[must_use]
pub(crate) fn networks_of(listing: &str) -> Vec<Network> {
    let mut networks: Vec<Network> = Vec::new();
    for line in listing.lines() {
        let fields = terse_fields(line);
        if fields.len() < FIELDS || fields[1].is_empty() {
            continue;
        }
        let security = fields[2].trim();
        let network = Network {
            ssid: fields[1].clone(),
            secure: !security.is_empty() && security != NO_SECURITY,
            bars: bars_of(fields[3].trim().parse().unwrap_or(0)),
            connected: fields[0].trim() == IN_USE,
        };
        match networks.iter_mut().find(|seen| seen.ssid == network.ssid) {
            Some(seen) if network.connected => *seen = network,
            Some(_) => {}
            None => networks.push(network),
        }
    }
    networks
}

fn terse_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars();
    while let Some(read) = chars.next() {
        match read {
            '\\' => {
                if let Some(escaped) = chars.next() {
                    field.push(escaped);
                }
            }
            ':' => fields.push(mem::take(&mut field)),
            _ => field.push(read),
        }
    }
    fields.push(field);
    fields
}

fn bars_of(signal: u32) -> u32 {
    (signal.min(SIGNAL_MOST) * BARS_MOST)
        .div_ceil(SIGNAL_MOST)
        .clamp(1, BARS_MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nmcli_terse_lines_become_networks_once_each() {
        let listing =
            " :Cafe\\: Guest:--:40\n*:Home:WPA2:87\n :Home:WPA2:30\n :Lab:WPA3:5\n :::0\n";
        let networks = networks_of(listing);
        assert_eq!(
            networks,
            [
                Network {
                    ssid: "Cafe: Guest".to_owned(),
                    secure: false,
                    bars: 2,
                    connected: false
                },
                Network {
                    ssid: "Home".to_owned(),
                    secure: true,
                    bars: 4,
                    connected: true
                },
                Network {
                    ssid: "Lab".to_owned(),
                    secure: true,
                    bars: 1,
                    connected: false
                },
            ]
        );
    }
}
