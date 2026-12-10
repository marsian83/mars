use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use mars_fetch::http::{self, Quoting};

const FILE_URI_PREFIX: &str = "file://";
const FILE_SCHEME_PREFIX: &str = "file:";
const AUTHORITY_MARK: &str = "//";
const LOCAL_HOST: &str = "localhost";

#[must_use]
pub fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if let Some(byte) = escaped_byte(&bytes[at..]) {
            decoded.push(byte);
            at += 3;
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    decoded
}

#[must_use]
pub fn percent_decode_lossy(text: &str) -> String {
    String::from_utf8_lossy(&percent_decode(text)).into_owned()
}

fn escaped_byte(bytes: &[u8]) -> Option<u8> {
    let [b'%', high, low, ..] = bytes else {
        return None;
    };
    let digit = |c: u8| char::from(c).to_digit(16);
    u8::try_from(digit(*high)? * 16 + digit(*low)?).ok()
}

fn local_path_bytes(after_scheme: &str) -> Option<Vec<u8>> {
    let with_slash = if after_scheme.starts_with('/') {
        after_scheme
    } else {
        let (host, _) = after_scheme.split_once('/')?;
        if !host.eq_ignore_ascii_case(LOCAL_HOST) {
            return None;
        }
        &after_scheme[host.len()..]
    };
    let path = with_slash.split(['?', '#']).next().unwrap_or_default();
    Some(percent_decode(path))
}

fn without_file_scheme(uri: &str) -> Option<&str> {
    let (scheme, rest) = uri.split_at_checked(FILE_SCHEME_PREFIX.len())?;
    if !scheme.eq_ignore_ascii_case(FILE_SCHEME_PREFIX) {
        return None;
    }
    match rest.strip_prefix(AUTHORITY_MARK) {
        Some(after_mark) => Some(after_mark),
        None => rest.starts_with('/').then_some(rest),
    }
}

#[must_use]
pub fn path(after_scheme: &str) -> Option<String> {
    local_path_bytes(after_scheme).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

#[must_use]
pub fn uri_path(uri: &str) -> Option<String> {
    path(without_file_scheme(uri)?)
}

#[must_use]
pub fn uri_path_buf(uri: &str) -> Option<PathBuf> {
    let bytes = local_path_bytes(without_file_scheme(uri)?)?;
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[must_use]
pub fn uri_of_path(path: &Path) -> String {
    format!(
        "{FILE_URI_PREFIX}{}",
        http::quote_bytes(path.as_os_str().as_bytes(), Quoting::FileUri)
    )
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn decodes_escapes_and_keeps_malformed_ones_literal() {
        assert_eq!(percent_decode_lossy("a%20b"), "a b");
        assert_eq!(percent_decode_lossy("100%"), "100%");
        assert_eq!(percent_decode_lossy("50%zz"), "50%zz");
        assert_eq!(percent_decode_lossy("%+1"), "%+1");
        assert_eq!(percent_decode_lossy("%41"), "A");
        assert_eq!(percent_decode_lossy("%C3%A9"), "é");
        assert_eq!(percent_decode_lossy("%ff"), "\u{fffd}");
    }

    #[test]
    fn local_hosts_only() {
        assert_eq!(uri_path("file:///home/a%20b").as_deref(), Some("/home/a b"));
        assert_eq!(uri_path("file://localhost/x").as_deref(), Some("/x"));
        assert_eq!(uri_path("file://other/x"), None);
        assert_eq!(uri_path("file:/x%20y").as_deref(), Some("/x y"));
        assert_eq!(uri_path("FILE:///x").as_deref(), Some("/x"));
        assert_eq!(uri_path("FILE://LOCALHOST/x").as_deref(), Some("/x"));
        assert_eq!(uri_path("file:"), None);
        assert_eq!(uri_path("file://"), None);
        assert_eq!(uri_path("fil\u{e9}:/x"), None);
        assert_eq!(uri_path("file:x"), None);
        assert_eq!(uri_path("file://x"), None);
        assert_eq!(uri_path("files:///x"), None);
        assert_eq!(uri_path("https://x/y"), None);
    }

    #[test]
    fn query_and_fragment_are_not_part_of_the_path() {
        assert_eq!(uri_path("file:///a/b?x=1#top").as_deref(), Some("/a/b"));
    }

    #[test]
    fn invalid_escapes_stay_in_the_path() {
        assert_eq!(uri_path("file:///a/100%").as_deref(), Some("/a/100%"));
    }

    #[test]
    fn paths_become_quoted_uris() {
        assert_eq!(
            uri_of_path(Path::new("/home/a b/ü#1.png")),
            "file:///home/a%20b/%C3%BC%231.png"
        );
        assert_eq!(
            uri_of_path(Path::new("/a/The (2008) [x]&y=1;@'!$*+,:.txt")),
            "file:///a/The%20(2008)%20%5Bx%5D&y=1%3B@'!$*+,:.txt"
        );
        assert_eq!(
            uri_of_path(Path::new("/%\"<>?#[]^`{|}\\")),
            "file:///%25%22%3C%3E%3F%23%5B%5D%5E%60%7B%7C%7D%5C"
        );
        assert_eq!(
            uri_of_path(Path::new(OsStr::from_bytes(b"/l\xe9n"))),
            "file:///l%E9n"
        );
    }

    #[test]
    fn path_buf_keeps_bytes_that_are_not_utf8() {
        let path = uri_path_buf("file:///a/%ff").unwrap();
        assert_eq!(path.as_os_str().as_encoded_bytes(), b"/a/\xff");
    }
}
