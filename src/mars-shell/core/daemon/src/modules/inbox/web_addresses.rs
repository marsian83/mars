use std::collections::HashSet;
use std::fmt::Write;
use std::fs;
use std::sync::LazyLock;

use regex::Regex;

use super::look;
use crate::util::py;

#[cfg(not(test))]
const SUFFIX_LIST: &str = "/usr/share/publicsuffix/public_suffix_list.dat";
#[cfg(test)]
const SUFFIX_LIST: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../daemon/tests/fixtures/inbox/public_suffix_list.dat"
);
const SUFFIX_LIST_NOTE: &str = "//";
const SCHEME: &str = "https://";
const ESCAPED_AMPERSAND: &str = "&amp;";
const LONGEST_LABEL: usize = 63;
const LONGEST_HOST: usize = 253;
const LONGEST_PORT: usize = 5;
const LONGEST_ENTITY: usize = 10;
const UNLINKED_ELEMENTS: [&str; 2] = ["a", "code"];
const PATH_STARTS: [char; 3] = ['/', '?', '#'];
const JOINERS: &str = ".@-=+&%$\\/~*`|^#:";
const CALL_OPENER: char = '(';

static WEB_ENDINGS: LazyLock<HashSet<Box<str>>> =
    LazyLock::new(|| match fs::read_to_string(SUFFIX_LIST) {
        Ok(list) => endings_in(&list),
        Err(error) => {
            log::warn!("inbox: no bare address is linked, {SUFFIX_LIST}: {error}");
            HashSet::new()
        }
    });

static COMBINING_MARK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\A\p{M}").expect("the combining mark pattern is valid"));

#[derive(Clone, Copy)]
struct ScannedPath {
    stop: usize,
    end: usize,
    ends_cleanly: bool,
}

enum Token<'made> {
    Tag(&'made str),
    Text { raw: &'made str, read: char },
}

impl<'made> Token<'made> {
    fn at(rest: &'made str) -> Option<Token<'made>> {
        let first = rest.chars().next()?;
        if first == '<'
            && let Some(end) = rest.find('>')
        {
            return Some(Token::Tag(&rest[..=end]));
        }
        if first == '&'
            && let Some(end) = rest
                .bytes()
                .take(LONGEST_ENTITY + 1)
                .position(|b| b == b';')
            && let Some(read) = entity_char(&rest[1..end])
        {
            return Some(Token::Text {
                raw: &rest[..=end],
                read,
            });
        }
        Some(Token::Text {
            raw: &rest[..first.len_utf8()],
            read: first,
        })
    }

    fn raw(&self) -> &'made str {
        match self {
            Token::Tag(raw) | Token::Text { raw, .. } => raw,
        }
    }
}

fn entity_char(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let hex = name.strip_prefix("#x")?;
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        }
    }
}

#[must_use]
pub(super) fn with_addresses_linked(made: &str) -> String {
    let mut out = String::with_capacity(made.len());
    let mut unlinked_inside: Option<&'static str> = None;
    let mut before: Option<char> = None;
    let mut last_path: Option<ScannedPath> = None;
    let mut at = 0;
    while let Some(token) = Token::at(&made[at..]) {
        if unlinked_inside.is_none()
            && opens_address(before)
            && let Some(end) = address_end(made, at, &mut last_path)
        {
            let address = &made[at..end];
            write!(out, "<a href=\"{SCHEME}{address}\">{address}</a>")
                .expect("writing to a String can't fail");
            before = address.chars().next_back();
            at = end;
            continue;
        }
        match token {
            Token::Tag(tag) => unlinked_inside = unlinked_after(tag, unlinked_inside),
            Token::Text { read, .. } => before = Some(read),
        }
        out.push_str(token.raw());
        at += token.raw().len();
    }
    out
}

fn unlinked_after(tag: &str, inside: Option<&'static str>) -> Option<&'static str> {
    let name = tag.trim_start_matches('<').trim_end_matches('>');
    if let Some(closing) = name.strip_prefix('/') {
        return inside.filter(|&element| element != closing);
    }
    let element = name.split(' ').next().unwrap_or(name);
    inside.or_else(|| UNLINKED_ELEMENTS.into_iter().find(|&e| e == element))
}

fn joins(c: char) -> bool {
    look::word(c) || JOINERS.contains(c) || COMBINING_MARK.is_match(c.encode_utf8(&mut [0; 4]))
}

fn opens_address(before: Option<char>) -> bool {
    before.is_none_or(|c| !joins(c))
}

fn endings_in(list: &str) -> HashSet<Box<str>> {
    list.lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|rule| !rule.starts_with(SUFFIX_LIST_NOTE))
        .map(|rule| rule.rsplit_once('.').map_or(rule, |(_, ending)| ending))
        .filter(|ending| ending.is_ascii())
        .map(|ending| ending.to_ascii_lowercase().into_boxed_str())
        .collect()
}

fn address_end(made: &str, at: usize, last_path: &mut Option<ScannedPath>) -> Option<usize> {
    let rest = &made[at..];
    let host = host_at(rest)?;
    let after_host = at + host.len() + port_length(&rest[host.len()..]);
    let (end, clean) = if made[after_host..].starts_with(PATH_STARTS) {
        let path = match *last_path {
            Some(path) if after_host < path.stop => path,
            _ => *last_path.insert(ScannedPath::at(made, after_host)),
        };
        (path.end, path.ends_cleanly)
    } else {
        (after_host, ends_cleanly(&made[after_host..]))
    };
    clean.then_some(end)
}

fn host_at(rest: &str) -> Option<&str> {
    if !rest.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let run = rest
        .bytes()
        .take_while(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        .count();
    let host = rest[..run].trim_end_matches('.');
    let (_, ending) = host.rsplit_once('.')?;
    let well_formed = host.split('.').all(|label| {
        (1..=LONGEST_LABEL).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
    });
    (well_formed
        && host.len() <= LONGEST_HOST
        && WEB_ENDINGS.contains(ending.to_ascii_lowercase().as_str()))
    .then_some(host)
}

fn port_length(rest: &str) -> usize {
    let Some(after_colon) = rest.strip_prefix(':') else {
        return 0;
    };
    let digits = after_colon.bytes().take_while(u8::is_ascii_digit).count();
    let joined = after_colon[digits..].chars().next().is_some_and(look::word);
    if (1..=LONGEST_PORT).contains(&digits) && !joined {
        1 + digits
    } else {
        0
    }
}

impl ScannedPath {
    fn at(made: &str, from: usize) -> ScannedPath {
        let mut stop = from;
        while let Some(Token::Text { raw, read }) = Token::at(&made[stop..]) {
            let one_char = raw.len() == read.len_utf8();
            if !(raw == ESCAPED_AMPERSAND || one_char && read != '<' && !py::space(read)) {
                break;
            }
            stop += raw.len();
        }
        let mut path = &made[from..stop];
        while !path.ends_with(ESCAPED_AMPERSAND)
            && let Some(trimmed) = path.strip_suffix(|c: char| look::LINK_ENDS_BEFORE.contains(c))
        {
            path = trimmed;
        }
        let end = from + path.len();
        ScannedPath {
            stop,
            end,
            ends_cleanly: ends_cleanly(&made[end..]),
        }
    }
}

fn ends_cleanly(rest: &str) -> bool {
    let mut at = 0;
    while let Some(Token::Text { raw, read }) = Token::at(&rest[at..]) {
        if !look::LINK_ENDS_BEFORE.contains(read) {
            return !joins(read) && read != CALL_OPENER;
        }
        at += raw.len();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::markup::{escape, markup};
    use super::*;

    fn linked(text: &str) -> String {
        with_addresses_linked(&escape(text))
    }

    fn link(address: &str) -> String {
        format!("<a href=\"https://{address}\">{address}</a>")
    }

    #[test]
    fn the_endings_are_the_last_label_of_every_rule_in_the_list() {
        let endings = endings_in(
            "// ===BEGIN ICANN DOMAINS===\ncom\nco.UK\n*.ck\n!www.ck\nрф\n\n// a note.org\n",
        );
        let mut found: Vec<_> = endings.iter().map(AsRef::as_ref).collect();
        found.sort_unstable();
        assert_eq!(found, ["ck", "com", "uk"]);
        assert!(endings_in("").is_empty());
    }

    #[test]
    fn a_name_with_a_real_ending_is_linked_in_any_case() {
        for text in [
            "n.alicedoe.me",
            "alicedoe.me",
            "x.com",
            "1.com",
            "README.md",
            "ok.so",
            "B.COM",
            "ASP.NET",
            "done.Now",
            "irctc.co.in",
            "docs.rs/serde",
            "self.user.id",
            "main.rs:42",
            "www.example.so",
        ] {
            assert_eq!(linked(text), link(text), "{text}");
        }
    }

    #[test]
    fn a_bare_address_is_linked_without_what_ends_its_sentence() {
        let cases = [
            ("see example.com.", format!("see {}.", link("example.com"))),
            ("(example.com)", format!("({})", link("example.com"))),
            ("“example.com”!", format!("“{}”!", link("example.com"))),
            ("example.com😀", format!("{}😀", link("example.com"))),
            (
                "x.com/a?b=1&c=2, ok",
                format!("{}, ok", link("x.com/a?b=1&amp;c=2")),
            ),
            ("“x.com/a”", format!("“{}”", link("x.com/a"))),
            ("x.com/a…", format!("{}…", link("x.com/a"))),
            ("ok.so?(x.com/a b", format!("{} b", link("ok.so?(x.com/a"))),
            ("my-site.co.uk:8080/x", link("my-site.co.uk:8080/x")),
            (
                "\"example.com\"",
                format!("&quot;{}&quot;", link("example.com")),
            ),
            (
                "print(self.user.id)",
                format!("print({})", link("self.user.id")),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(linked(text), expected, "{text}");
        }
    }

    #[test]
    fn a_name_without_a_real_ending_or_joined_to_words_stays_words() {
        for text in [
            "foo.bar.baz",
            "hello.wurld",
            "v1.2.3",
            "192.168.1.1",
            "e.g. this, i.e. that",
            "bob@example.com",
            "src/main.rs",
            "~/notes.com",
            "foo_bar.com",
            "df.info()",
            "AT&T.com",
            "example.com's page",
            "veo.co\u{301}mo",
            "x.com-ish",
            "x.comfoo",
            "#tag.com",
            "a..com",
            "-x.com",
            "x-.com",
            "mailto:x.com",
            "example.com:42:10",
            "example.com.au1",
        ] {
            assert_eq!(linked(text), escape(text), "{text}");
        }
    }

    #[test]
    fn a_path_is_scanned_once_however_many_addresses_start_inside_it() {
        let crafted = format!("a.io/{}\"x", "(b.io/".repeat(20_000));
        let started = std::time::Instant::now();
        assert_eq!(linked(&crafted), escape(&crafted));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        let closers = format!("a.io/{}{}\"x", "(b.io/".repeat(20_000), ")".repeat(20_000));
        assert_eq!(linked(&closers), escape(&closers));
    }

    #[test]
    fn marks_wrap_the_link_and_code_or_a_mention_keeps_its_words() {
        assert_eq!(
            markup("*example.com* and _x.com/ab_", &[]),
            format!(
                "<b>{}</b> and <i>{}</i>",
                link("example.com"),
                link("x.com/ab")
            )
        );
        assert_eq!(
            markup("`example.com`", &[]),
            "<code>&#x2009;example.com&#x2009;</code>"
        );
        assert_eq!(
            markup("```\nexample.com\n``` then x.com", &[]),
            format!("<code>example.com</code> then {}", link("x.com"))
        );
        assert_eq!(
            markup("@bob.com hi", &["bob.com".to_string()]),
            "<a href=\"mention:0\"><b>@bob.com</b></a> hi"
        );
        assert_eq!(
            markup("https://example.com/a and example.org", &[]),
            "<a href=\"https://example.com/a\">https://example.com/a</a> and \
             <a href=\"https://example.org\">example.org</a>"
        );
    }
}
