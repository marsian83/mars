use std::fmt::Write as _;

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
