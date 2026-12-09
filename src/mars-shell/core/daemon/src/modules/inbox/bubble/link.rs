use serde_json::{Map, Value};

use super::super::look::text;
use crate::util::py;

const WIDE_LINK_RATIO: f64 = 1.3;

fn scheme_ends(url: &str) -> Option<usize> {
    let colon = url.find(':')?;
    let scheme = &url[..colon];
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    valid.then_some(colon + 1)
}

pub(super) fn site(url: &str) -> String {
    let whole = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    let after_scheme = scheme_ends(&whole).map_or(whole.as_str(), |at| &whole[at..]);
    let Some(rest) = after_scheme.strip_prefix("//") else {
        return String::new();
    };
    let netloc = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_and_port = netloc.rsplit('@').next().unwrap_or("");
    let host = match host_and_port.split_once('[') {
        Some((_, bracketed)) => bracketed.split(']').next().unwrap_or(""),
        None => host_and_port.split(':').next().unwrap_or(""),
    };
    let lowered = host.to_lowercase();
    lowered
        .strip_prefix("www.")
        .map_or(lowered.clone(), str::to_string)
}

fn href(url: &str) -> String {
    if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    }
}

pub(crate) fn linkable(url: &str) -> bool {
    let lowered = url.trim_start().to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lowered.starts_with(scheme))
}

pub(super) fn link_fields(m: &Map<String, Value>, out: &mut Map<String, Value>) {
    let (width, height) = (
        py::number(m.get("width"), 0.0),
        py::number(m.get("height"), 0.0),
    );
    let tall = WIDE_LINK_RATIO * height;
    let wide = py::truthy_opt(m.get("poster")) && width >= tall && tall > 0.0;
    out.insert("wide".into(), wide.into());
    let url = text(m, "url");
    if !url.is_empty() {
        out.insert("site".into(), site(url).into());
        let link = href(url);
        if linkable(&link) {
            out.insert("href".into(), link.into());
        }
    }
}
