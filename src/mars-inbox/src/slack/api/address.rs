use std::fmt::Write as _;
use std::net::IpAddr;

pub(in crate::slack) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            write!(out, "%{byte:02X}").ok();
        }
    }
    out
}

pub(in crate::slack) fn host_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@')).then_some(host)
}

pub(super) fn host_is_internal(url: &str) -> bool {
    let Some(after) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = after.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = match authority.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or(authority),
    };
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
        }
        Ok(IpAddr::V6(ip)) => {
            let octets = ip.octets();
            ip.is_loopback()
                || ip.is_unspecified()
                || octets[0] & 0xfe == 0xfc
                || (octets[0] == 0xfe && octets[1] & 0xc0 == 0x80)
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_percent_encoded_for_a_form() {
        assert_eq!(encode("?a=b&c d/é"), "%3Fa%3Db%26c%20d%2F%C3%A9");
    }

    #[test]
    fn the_host_is_that_of_an_https_address_without_credentials() {
        assert_eq!(
            host_of("https://files.slack.com/files-pri/T1-F1/x.png"),
            Some("files.slack.com")
        );
        assert_eq!(host_of("https://evil.com@files.slack.com/"), None);
        assert_eq!(host_of("http://files.slack.com/"), None);
    }
}
