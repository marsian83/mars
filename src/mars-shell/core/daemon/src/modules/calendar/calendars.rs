use std::fmt::Write;
use std::sync::OnceLock;

use regex::Regex;
use sha2::Digest;
use sha2::Sha256;

use crate::util::py;

const COLORS: [&str; 7] = [
    "accent", "purple", "green", "orange", "yellow", "teal", "red",
];

const CACHE_NAME_HEX_DIGITS: usize = 24;

const PROVIDERS: [(&str, &str); 5] = [
    ("google", "Google"),
    ("outlook", "Outlook"),
    ("office", "Outlook"),
    ("icloud", "iCloud"),
    ("fastmail", "Fastmail"),
];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Calendar {
    pub url: String,
    pub color: String,
    pub name: String,
}

impl Calendar {
    #[must_use]
    pub(super) fn place(&self) -> String {
        static HOST: OnceLock<Regex> = OnceLock::new();
        let host_pattern = HOST.get_or_init(|| {
            Regex::new(r"^\w+://([^/\n]+)").expect("the host pattern is a valid regex")
        });
        let host = host_pattern
            .captures(&self.url)
            .map_or_else(|| self.url.clone(), |found| found[1].to_string())
            .to_lowercase();
        for (part, provider) in PROVIDERS {
            if host.contains(part) {
                return provider.into();
            }
        }
        host.strip_prefix("www.").unwrap_or(&host).to_string()
    }
}

#[must_use]
pub(super) fn configured(text: &str) -> Vec<Calendar> {
    let mut calendars: Vec<Calendar> = Vec::new();
    for line in py::splitlines(text) {
        let words = py::split(line);
        let Some((first, rest)) = words.split_first() else {
            continue;
        };
        if first.starts_with('#') {
            continue;
        }
        let url = match first.strip_prefix("webcal://") {
            Some(rest) => format!("https://{rest}"),
            None => (*first).to_string(),
        };
        let mut rest: Vec<&str> = rest.to_vec();
        let color = if rest.first().is_some_and(|word| COLORS.contains(word)) {
            rest.remove(0).to_string()
        } else {
            COLORS[calendars.len() % COLORS.len()].to_string()
        };
        calendars.push(Calendar {
            url,
            color,
            name: rest.join(" "),
        });
    }
    calendars
}

#[must_use]
pub(super) fn cache_name(url: &str) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(url.as_bytes()) {
        write!(hex, "{byte:02x}").expect("writing to a String never fails");
    }
    format!("{}.ics", &hex[..CACHE_NAME_HEX_DIGITS])
}

const CONFIG_HEADER: &str =
    "# the calendar panel's calendars: link, color, name (its Calendars page writes this)\n";
const UNNAMED: &str = "Calendar";

#[must_use]
pub(super) fn link(text: &str) -> Option<String> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    let link_pattern = LINK.get_or_init(|| {
        Regex::new(r"^(?:https?|webcals?)://\S+$").expect("the link pattern is a valid regex")
    });
    let text = py::strip(text);
    if !link_pattern.is_match(text) {
        return None;
    }
    let web_address = text
        .strip_prefix("webcal://")
        .or_else(|| text.strip_prefix("webcals://"));
    Some(match web_address {
        Some(rest) => format!("https://{rest}"),
        None => text.to_string(),
    })
}

#[must_use]
pub(super) fn least_used_color(taken: &[Calendar]) -> &'static str {
    let uses = |color: &str| {
        taken
            .iter()
            .filter(|calendar| calendar.color == color)
            .count()
    };
    COLORS
        .into_iter()
        .min_by_key(|color| uses(color))
        .expect("COLORS is not empty")
}

#[must_use]
pub(super) fn name_in(head: &str) -> String {
    static NAME: OnceLock<Regex> = OnceLock::new();
    let name_pattern = NAME.get_or_init(|| {
        Regex::new(r"(?m)^X-WR-CALNAME:(.*)$").expect("the name pattern is a valid regex")
    });
    let name = name_pattern
        .captures(head)
        .map_or("", |found| {
            py::strip(found.get(1).map_or("", |name| name.as_str()))
        })
        .replace("\\,", ",");
    if name.is_empty() {
        UNNAMED.to_string()
    } else {
        name
    }
}

#[must_use]
pub(super) fn config_text(calendars: &[Calendar]) -> String {
    let mut text = String::from(CONFIG_HEADER);
    for calendar in calendars {
        let line = format!("{} {} {}", calendar.url, calendar.color, calendar.name);
        text.push_str(line.trim_end_matches(py::space));
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webcal_and_webcals_links_are_read_as_https() {
        assert_eq!(
            link(" webcal://example.org/a.ics ").as_deref(),
            Some("https://example.org/a.ics")
        );
        assert_eq!(
            link("webcals://example.org/a.ics").as_deref(),
            Some("https://example.org/a.ics")
        );
        assert_eq!(link("webcal:example.org/a.ics"), None);
        assert_eq!(link("ftp://example.org/a.ics"), None);
    }
}
