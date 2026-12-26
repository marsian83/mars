use std::net::Ipv4Addr;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Map;
use serde_json::Value;
use tokio::time::Instant;

use super::view;
use crate::util::py;

const DNS_SERVERS_SHOWN: usize = 2;
const ADDRESSES_SETTLE: Duration = Duration::from_secs(20);
const LEASE_REFRESH: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct LinkAddresses {
    network: Option<String>,
    interface: String,
    settles_by: Option<Instant>,
    read_at: Option<Instant>,
    pub(super) values: Map<String, Value>,
}

impl LinkAddresses {
    pub(super) fn follow(&mut self, link: &view::Read, now: Instant) -> bool {
        let network = link
            .connected
            .as_deref()
            .filter(|_| view::joined_states(&link.state));
        if self.network.as_deref() == network && self.interface == link.ifname {
            return false;
        }
        self.network = network.map(str::to_owned);
        self.interface.clone_from(&link.ifname);
        self.values.clear();
        self.read_at = None;
        self.settles_by = network.map(|_| now + ADDRESSES_SETTLE);
        true
    }

    pub(super) fn changed(&mut self, now: Instant) {
        self.settles_by = Some(now + ADDRESSES_SETTLE);
    }

    pub(super) fn refresh(&mut self) {
        self.read_at = None;
    }

    pub(super) fn due(&self, now: Instant) -> bool {
        self.network.is_some()
            && self.read_at.is_none_or(|read| {
                self.settles_by.is_some_and(|end| read <= end)
                    || now.duration_since(read) >= LEASE_REFRESH
            })
    }

    pub(super) fn received(&mut self, values: Map<String, Value>, now: Instant) {
        self.values = values;
        self.read_at = Some(now);
    }
}

fn output_of(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn subnet_mask(prefix: u64) -> Option<String> {
    let host_bits = 32_u32.checked_sub(u32::try_from(prefix).ok()?)?;
    let mask = u32::MAX.checked_shl(host_bits).unwrap_or(0);
    Some(Ipv4Addr::from(mask).to_string())
}

pub(super) fn addresses(ifname: &str) -> Map<String, Value> {
    let run = |args: &[&str]| output_of(args[0], &args[1..]);
    let mut out = Map::new();
    for k in ["ip4", "ip6", "router", "dns"] {
        out.insert(k.into(), Value::Null);
    }
    let addr = run(&["ip", "-j", "addr", "show", "dev", ifname]);
    let routes = run(&["ip", "-j", "route", "show", "default", "dev", ifname]);
    if let (Ok(Value::Array(links)), Ok(routes)) = (
        serde_json::from_str::<Value>(if addr.is_empty() { "[]" } else { &addr }),
        serde_json::from_str::<Value>(if routes.is_empty() { "[]" } else { &routes }),
    ) {
        for link in &links {
            for a in link
                .get("addr_info")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let fam = a.get("family").and_then(Value::as_str);
                if fam == Some("inet") && out["ip4"].is_null() {
                    out.insert("ip4".into(), a.get("local").cloned().unwrap_or(Value::Null));
                    let prefix = a.get("prefixlen").and_then(Value::as_u64);
                    out.insert("mask".into(), prefix.and_then(subnet_mask).into());
                } else if fam == Some("inet6")
                    && a.get("scope").and_then(Value::as_str) == Some("global")
                    && out["ip6"].is_null()
                {
                    out.insert("ip6".into(), a.get("local").cloned().unwrap_or(Value::Null));
                }
            }
        }
        if let Some(gw) = routes
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|r| r.get("gateway").filter(|g| py::truthy(g)).cloned())
        {
            out.insert("router".into(), gw);
        }
    }
    let dns = run(&["resolvectl", "dns", ifname]);
    let servers: Vec<&str> = dns
        .split_once(':')
        .map_or("", |(_, r)| r)
        .split_whitespace()
        .collect();
    if !servers.is_empty() {
        let shown = &servers[..servers.len().min(DNS_SERVERS_SHOWN)];
        out.insert("dns".into(), shown.join(", ").into());
        out.insert("dns_servers".into(), servers.into());
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn joined() -> view::Read {
        let mut link = view::read(None, &BTreeMap::new());
        link.state = "connected".into();
        link.connected = Some("/network".into());
        link
    }

    #[test]
    fn a_join_before_dhcp_finishes_keeps_reading_then_checking_for_lease_changes() {
        let start = Instant::now();
        let mut info = LinkAddresses::default();
        let link = joined();
        assert!(info.follow(&link, start));
        assert!(info.due(start));
        info.received(Map::new(), start);
        assert!(info.due(start + Duration::from_secs(2)));
        let settled = start + ADDRESSES_SETTLE + Duration::from_secs(1);
        assert!(info.due(settled));
        info.received(Map::new(), settled);
        assert!(!info.follow(&link, settled));
        assert!(!info.due(settled));
        assert!(info.due(settled + LEASE_REFRESH));
        info.refresh();
        assert!(info.due(settled));
        info.received(Map::new(), settled);
        info.changed(settled);
        assert!(info.due(settled));
    }

    #[test]
    fn a_disconnect_between_ticks_forgets_the_lease_even_if_iwd_reuses_the_network_path() {
        let now = Instant::now();
        let mut link = joined();
        let mut info = LinkAddresses::default();
        info.follow(&link, now);
        let mut values = Map::new();
        values.insert("ip4".into(), "192.0.2.1".into());
        let later = now + LEASE_REFRESH;
        info.received(values, later);
        link.state = "disconnected".into();
        assert!(info.follow(&link, later));
        assert!(!info.due(later));
        link.state = "connected".into();
        assert!(info.follow(&link, later));
        assert!(info.values.is_empty());
        assert!(info.due(later));
    }
}
