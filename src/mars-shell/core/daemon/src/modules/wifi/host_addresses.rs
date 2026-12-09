use std::net::Ipv4Addr;
use std::process::{Command, Stdio};

use serde_json::{Map, Value};

use crate::util::py;

const DNS_SERVERS_SHOWN: usize = 2;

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
