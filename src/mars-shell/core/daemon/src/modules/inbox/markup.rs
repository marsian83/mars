use std::borrow::Cow;
use std::fmt::Write;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use super::look::{self, Piece};
use super::web_addresses;
use crate::util::py;

const QUOTE_BAR: &str = "<font color=\"#73808080\">\u{258e}</font> ";
const BULLET: &str = "\u{2022} ";
const QUOTE_MARK: &str = "&gt;";
const MARK_TAGS: [(char, &str); 3] = [('*', "b"), ('_', "i"), ('~', "s")];
const UNPAIRED_TAGS: [&str; 2] = ["a", "img"];
const EMOJI_PIXELS: u32 = 18;
const PICTURE_TAG: &str = "<img ";
const PERSON_SIGN: char = '@';
const CHANNEL_SIGN: char = '#';
const CHANNEL_ID_STARTS: [char; 2] = ['C', 'G'];
const CODE_MARK: char = '`';
const THIN_SPACE: char = '\u{2009}';
const EXCERPT_BEFORE: usize = 40;
const EXCERPT_AFTER: usize = 120;
const MOST_EMOJI: usize = 12;
const CODE_LOOK_BACK: usize = 5;
const CURRENCIES: [&str; 7] = ["₹", "rs", "rs.", "inr", "$", "€", "£"];
const CODE_WORDS: [&str; 10] = [
    "otp",
    "code",
    "passcode",
    "password",
    "verification",
    "verify",
    "one[- ]time",
    "2fa",
    "login",
    "sign[- ]in",
];

static CODE_WORD_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let mut patterns: Vec<Regex> = CODE_WORDS
        .iter()
        .map(|word| Regex::new(&format!("^(?i:{word})")).expect("a code word is a valid pattern"))
        .collect();
    patterns.push(Regex::new("^PIN").expect("PIN is a valid pattern"));
    patterns
});
static DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d$").expect("the decimal pattern is valid"));

#[derive(Clone, Copy, PartialEq, Eq)]
enum Marks {
    Kept,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NamedLink {
    pub words: String,
    pub address: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CustomEmoji {
    pub name: String,
    pub picture: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Dressing {
    pub links: Vec<NamedLink>,
    pub emoji: Vec<CustomEmoji>,
    pub mention_ids: Vec<String>,
}

fn pairs(m: &Map<String, Value>, key: &str) -> Vec<(String, String)> {
    let pair = |item: &Value| {
        let field = |i: usize| Some(item.get(i)?.as_str()?.to_string());
        Some((field(0)?, field(1)?))
    };
    m.get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(pair).collect())
        .unwrap_or_default()
}

impl Dressing {
    pub(super) fn of(m: &Map<String, Value>) -> Dressing {
        let links = pairs(m, "links")
            .into_iter()
            .map(|(words, address)| NamedLink { words, address })
            .collect();
        let mention_ids = m
            .get("mention_ids")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .map(|id| id.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        Dressing {
            links,
            emoji: custom_emoji(m),
            mention_ids,
        }
    }
}

pub(super) fn custom_emoji(m: &Map<String, Value>) -> Vec<CustomEmoji> {
    pairs(m, "emoji")
        .into_iter()
        .map(|(name, picture)| CustomEmoji { name, picture })
        .collect()
}

fn is_channel_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| CHANNEL_ID_STARTS.contains(&c))
        && chars.clone().next().is_some()
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

struct Mention {
    name: String,
    index: usize,
    sign: char,
}

struct Names {
    mentions: Vec<Mention>,
    links: Vec<NamedLink>,
    emoji: Vec<CustomEmoji>,
    starts: Vec<char>,
}

enum Named<'a> {
    Words(&'a str),
    Mention {
        name: &'a str,
        index: usize,
        sign: char,
    },
    Link {
        words: &'a str,
        address: &'a str,
    },
    Emoji {
        picture: &'a str,
    },
}

impl Names {
    fn new(names: &[String], dressing: &Dressing) -> Names {
        let mut mentions: Vec<Mention> = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let escaped = escape(name);
            let id = dressing.mention_ids.get(index).map_or("", String::as_str);
            let sign = if is_channel_id(id) {
                CHANNEL_SIGN
            } else {
                PERSON_SIGN
            };
            let known = mentions.iter().any(|m| m.name == escaped && m.sign == sign);
            if !name.is_empty() && !known {
                mentions.push(Mention {
                    name: escaped,
                    index,
                    sign,
                });
            }
        }
        mentions.sort_by_key(|m| std::cmp::Reverse(m.name.chars().count()));
        let mut links: Vec<NamedLink> = dressing
            .links
            .iter()
            .filter(|link| !link.words.is_empty())
            .map(|link| NamedLink {
                words: escape(&link.words),
                address: escape(&link.address),
            })
            .collect();
        links.sort_by_key(|link| std::cmp::Reverse(link.words.chars().count()));
        let emoji: Vec<CustomEmoji> = dressing
            .emoji
            .iter()
            .map(|e| CustomEmoji {
                name: escape(&e.name),
                picture: escape(&e.picture),
            })
            .collect();
        let mut starts: Vec<char> = mentions.iter().map(|m| m.sign).collect();
        starts.extend(links.iter().filter_map(|link| link.words.chars().next()));
        starts.extend(emoji.iter().filter_map(|e| e.name.chars().next()));
        starts.sort_unstable();
        starts.dedup();
        Names {
            mentions,
            links,
            emoji,
            starts,
        }
    }

    fn mentioned_at<'a>(&self, text: &'a str, start: usize) -> Option<(usize, Named<'a>)> {
        let rest = &text[start..];
        let sign = rest.chars().next()?;
        let after_sign = &rest[sign.len_utf8()..];
        if sign == CHANNEL_SIGN && !starts_a_word(text, start) {
            return None;
        }
        self.mentions.iter().find_map(|m| {
            let after = after_sign
                .strip_prefix(m.name.as_str())
                .filter(|_| m.sign == sign)?;
            let ends = after.chars().next().is_none_or(|c| !look::word(c));
            let length = sign.len_utf8() + m.name.len();
            let named = Named::Mention {
                name: &after_sign[..m.name.len()],
                index: m.index,
                sign,
            };
            ends.then_some((length, named))
        })
    }

    fn linked_at<'a>(
        &'a self,
        text: &'a str,
        start: usize,
        linked: &mut [bool],
    ) -> Option<(usize, Named<'a>)> {
        let rest = &text[start..];
        let (at, link) = self.links.iter().enumerate().find(|(at, l)| {
            !linked[*at] && rest.starts_with(&l.words) && whole_words(text, start, l.words.len())
        })?;
        linked[at] = true;
        let words = &rest[..link.words.len()];
        let address = link.address.as_str();
        Some((words.len(), Named::Link { words, address }))
    }

    fn emoji_at<'a>(&'a self, text: &'a str, start: usize) -> Option<(usize, Named<'a>)> {
        let rest = &text[start..];
        let emoji = self
            .emoji
            .iter()
            .find(|e| rest.starts_with(&e.name) && whole_words(text, start, e.name.len()))?;
        let picture = emoji.picture.as_str();
        Some((emoji.name.len(), Named::Emoji { picture }))
    }

    fn named_at<'a>(
        &'a self,
        text: &'a str,
        start: usize,
        linked: &mut [bool],
    ) -> Option<(usize, Named<'a>)> {
        self.mentioned_at(text, start)
            .or_else(|| self.linked_at(text, start, linked))
            .or_else(|| self.emoji_at(text, start))
    }

    fn split<'a>(&'a self, text: &'a str) -> Vec<Named<'a>> {
        let mut out = Vec::new();
        let mut linked = vec![false; self.links.len()];
        let mut words_from = 0;
        let mut at = 0;
        while let Some(c) = text[at..].chars().next() {
            let start = at;
            at += c.len_utf8();
            if let Some(end) = kept_whole_from(text, start) {
                at = end;
                continue;
            }
            if !self.starts.contains(&c) {
                continue;
            }
            let Some((length, named)) = self.named_at(text, start, &mut linked) else {
                continue;
            };
            out.push(Named::Words(&text[words_from..start]));
            out.push(named);
            words_from = start + length;
            at = words_from;
        }
        out.push(Named::Words(&text[words_from..]));
        out
    }
}

fn kept_whole_from(text: &str, start: usize) -> Option<usize> {
    let closing = match text[start..].chars().next()? {
        '&' => ';',
        '<' => '>',
        _ => return None,
    };
    text[start..].find(closing).map(|end| start + end + 1)
}

fn starts_a_word(text: &str, start: usize) -> bool {
    text[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !look::word(c))
}

fn whole_words(text: &str, start: usize, length: usize) -> bool {
    let words = &text[start..start + length];
    let first_is_word = words.chars().next().is_some_and(look::word);
    let last_is_word = words.chars().next_back().is_some_and(look::word);
    let after = text[start + length..].chars().next();
    (!first_is_word || starts_a_word(text, start))
        && (!last_is_word || after.is_none_or(|c| !look::word(c)))
}

pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\'' => out.push_str("&apos;"),
            '"' => out.push_str("&quot;"),
            '\u{1}'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{7f}'..='\u{84}'
            | '\u{86}'..='\u{9f}' => {
                write!(out, "&#x{:x};", u32::from(c)).expect("writing to a String can't fail");
            }
            _ => out.push(c),
        }
    }
    out
}

pub(super) fn message_rich(words: &str, m: &Map<String, Value>) -> String {
    let mentions: Vec<String> = m
        .get("mentions")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    dressed(words, &mentions, &Dressing::of(m))
}

#[cfg(test)]
pub(super) fn markup(text: &str, mentions: &[String]) -> String {
    dressed(text, mentions, &Dressing::default())
}

pub(super) fn dressed(text: &str, mentions: &[String], dressing: &Dressing) -> String {
    let mentions = Names::new(mentions, dressing);
    let mut made = String::new();
    let mut at = 0;
    for block in look::BLOCK.captures_iter(text) {
        let (Some(whole), Some(inside)) = (block.get(0), block.get(1)) else {
            continue;
        };
        made.push_str(&inline(&text[at..whole.start()], &mentions, Marks::Kept));
        let code = escape(inside.as_str().trim_matches('\n'));
        write!(made, "<code>{code}</code>").expect("writing to a String can't fail");
        at = whole.end();
    }
    made.push_str(&inline(&text[at..], &mentions, Marks::Kept));
    if !nests(&made) {
        made = inline(text, &mentions, Marks::Plain);
    }
    with_spaces_kept(&made)
}

pub(super) fn linked(text: &str) -> String {
    let nothing_named = Names::new(&[], &Dressing::default());
    with_spaces_kept(&inline(text, &nothing_named, Marks::Plain))
}

fn inline(text: &str, mentions: &Names, marks: Marks) -> String {
    let mut out = String::new();
    let mut at = 0;
    let mut first = true;
    for link in look::LINK.find_iter(text) {
        out.push_str(&words(&text[at..link.start()], mentions, marks, first));
        let url = escape(link.as_str());
        write!(out, "<a href=\"{url}\">{url}</a>").expect("writing to a String can't fail");
        at = link.end();
        first = false;
    }
    out.push_str(&words(&text[at..], mentions, marks, first));
    out
}

fn words(text: &str, mentions: &Names, marks: Marks, first: bool) -> String {
    let escaped = escape(text);
    let lined = if marks == Marks::Kept {
        quotes_and_bullets(&escaped, first)
    } else {
        escaped
    };
    let mut out = String::new();
    for piece in mentions.split(&lined) {
        match piece {
            Named::Mention { name, index, sign } => {
                write!(out, "<a href=\"mention:{index}\"><b>{sign}{name}</b></a>")
                    .expect("writing to a String can't fail");
            }
            Named::Link { words, address } if super::bubble::linkable(address) => {
                write!(out, "<a href=\"{address}\">{words}</a>")
                    .expect("writing to a String can't fail");
            }
            Named::Emoji { picture } => {
                write!(
                    out,
                    "<img src=\"file://{picture}\" width=\"{EMOJI_PIXELS}\" height=\"{EMOJI_PIXELS}\">"
                )
                .expect("writing to a String can't fail");
            }
            Named::Words(words) => {
                let made = if marks == Marks::Kept {
                    Cow::Owned(marked(words))
                } else {
                    Cow::Borrowed(words)
                };
                out.push_str(&web_addresses::with_addresses_linked(&made));
            }
            Named::Link { words, .. } => out.push_str(words),
        }
    }
    out
}

fn quotes_and_bullets(text: &str, first: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let starts_line = first || n > 0;
        if let Some(quoted) = line.strip_prefix(QUOTE_MARK).filter(|_| starts_line) {
            out.push_str(QUOTE_BAR);
            out.push_str(quoted.strip_prefix(' ').unwrap_or(quoted));
        } else if starts_line && bulleted(line) {
            out.push_str(BULLET);
            out.push_str(&line[2..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

fn bulleted(line: &str) -> bool {
    let mut chars = line.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some('*' | '-'), Some(' '), Some(c)) if !py::space(c)
    )
}

fn marked(text: &str) -> String {
    let mut out = String::new();
    for piece in look::split_marks(text, CODE_MARK) {
        match piece {
            Piece::Marked(code) => write!(out, "<code>{THIN_SPACE}{code}{THIN_SPACE}</code>")
                .expect("writing to a String can't fail"),
            Piece::Plain(words) => out.push_str(&styled_marks(words)),
        }
    }
    out
}

fn styled_marks(words: String) -> String {
    let mut text = words;
    for (mark, tag) in MARK_TAGS {
        text = look::split_marks(&text, mark)
            .into_iter()
            .map(|piece| match piece {
                Piece::Plain(plain) => plain,
                Piece::Marked(inside) => format!("<{tag}>{inside}</{tag}>"),
            })
            .collect();
    }
    text
}

fn tags(made: &str) -> impl Iterator<Item = &str> {
    made.split('<')
        .skip(1)
        .filter_map(|after| after.split_once('>').map(|(tag, _)| tag))
}

fn nests(made: &str) -> bool {
    let mut open: Vec<&str> = Vec::new();
    for tag in tags(made) {
        if let Some(closing) = tag.strip_prefix('/') {
            if !UNPAIRED_TAGS.contains(&closing) && open.pop() != Some(closing) {
                return false;
            }
            continue;
        }
        let name = tag.split(' ').next().unwrap_or(tag);
        if !UNPAIRED_TAGS.contains(&name) {
            open.push(name);
        }
    }
    open.is_empty()
}

pub(super) fn with_spaces_kept(made: &str) -> String {
    let mut out = String::with_capacity(made.len());
    let mut after_space = true;
    let mut rest = made;
    while let Some(c) = rest.chars().next() {
        let kept_whole = match c {
            '<' => rest.find('>').map(|end| end + 1),
            '&' => rest.find(';').map(|end| end + 1),
            _ => None,
        };
        if let Some(length) = kept_whole {
            out.push_str(&rest[..length]);
            after_space &= c == '<' && !rest.starts_with(PICTURE_TAG);
            rest = &rest[length..];
            continue;
        }
        if c == '\n' {
            out.push_str("<br>");
        } else if c == ' ' && !after_space {
            out.push(' ');
        } else if py::space(c) {
            write!(out, "&#x{:x};", u32::from(c)).expect("writing to a String can't fail");
        } else {
            out.push(c);
        }
        after_space = py::space(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

pub(super) fn big(text: &str) -> bool {
    let stripped = py::strip(text);
    let count = stripped.chars().count();
    (1..=MOST_EMOJI).contains(&count) && stripped.chars().all(emoji_only)
}

fn emoji_only(c: char) -> bool {
    matches!(c,
        '\u{1f000}'..='\u{1faff}'
        | '\u{2600}'..='\u{27bf}'
        | '\u{2b00}'..='\u{2bff}'
        | '\u{200d}'
        | '\u{fe0f}'
        | '\u{e0020}'..='\u{e007f}')
}

fn text_style(c: char) -> bool {
    matches!(c,
        '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
        | '\u{2194}'..='\u{2199}' | '\u{21a9}' | '\u{21aa}' | '\u{2300}'..='\u{23ff}'
        | '\u{24c2}' | '\u{25aa}'..='\u{25fe}' | '\u{2600}'..='\u{27bf}' | '\u{2934}'
        | '\u{2935}' | '\u{2b05}'..='\u{2b55}' | '\u{3030}' | '\u{303d}' | '\u{3297}'
        | '\u{3299}')
}

fn asks_how_drawn(c: char) -> bool {
    matches!(c, '\u{fe0e}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

pub(super) fn emoji_style(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if text_style(c) && !chars.peek().is_some_and(|&next| asks_how_drawn(next)) {
            out.push('\u{fe0f}');
        }
    }
    out
}

fn decimal(c: char) -> bool {
    let mut buffer = [0; 4];
    DECIMAL.is_match(c.encode_utf8(&mut buffer))
}

fn says_code(text: &str) -> bool {
    let mut before: Option<char> = None;
    for (at, c) in text.char_indices() {
        if !before.is_some_and(look::word) {
            let rest = &text[at..];
            let found = CODE_WORD_PATTERNS.iter().any(|pattern| {
                pattern
                    .find(rest)
                    .is_some_and(|word| !rest[word.end()..].chars().next().is_some_and(look::word))
            });
            if found {
                return true;
            }
        }
        before = Some(c);
    }
    false
}

fn digits_end(chars: &[char], start: usize) -> Option<usize> {
    let ends_well = |end: usize| {
        let next = chars.get(end).copied();
        let after = chars.get(end + 1).copied();
        !(next.is_some_and(look::word)
            || matches!(next, Some('.' | ',')) && after.is_some_and(decimal))
    };
    let run = |from: usize, most: usize| {
        chars[from..]
            .iter()
            .take(most)
            .take_while(|&&c| decimal(c))
            .count()
    };
    let grouped = run(start, 3) == 3
        && matches!(chars.get(start + 3), Some('-' | ' '))
        && run(start + 4, 3) == 3;
    if grouped && ends_well(start + 7) {
        return Some(start + 7);
    }
    (4..=run(start, 8))
        .rev()
        .map(|length| start + length)
        .find(|&end| ends_well(end))
}

fn starts_digits(chars: &[char], start: usize) -> bool {
    let before = start.checked_sub(1).map(|i| chars[i]);
    let two_before = start.checked_sub(2).map(|i| chars[i]);
    !(before.is_some_and(look::word)
        || matches!(before, Some('.' | ',')) && two_before.is_some_and(decimal))
}

fn after_currency(chars: &[char], start: usize) -> bool {
    let before: String = chars[start.saturating_sub(CODE_LOOK_BACK)..start]
        .iter()
        .collect();
    let lowered = before.to_lowercase();
    let trimmed = lowered.trim_end_matches(py::space);
    CURRENCIES.iter().any(|sign| trimmed.ends_with(sign))
}

pub(super) fn one_time_code(text: &str) -> Option<String> {
    if !says_code(text) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0;
    while start < chars.len() {
        let end = starts_digits(&chars, start)
            .then(|| digits_end(&chars, start))
            .flatten();
        let Some(end) = end else {
            start += 1;
            continue;
        };
        let digits: String = chars[start..end].iter().filter(|&&c| decimal(c)).collect();
        let year =
            digits.chars().count() == 4 && (digits.starts_with("19") || digits.starts_with("20"));
        if !after_currency(&chars, start) && !year {
            return Some(digits);
        }
        start = end;
    }
    None
}

pub(super) fn excerpt(text: &str, query: &str) -> String {
    let flat: Vec<char> = py::split(text).join(" ").chars().collect();
    let lowered: Vec<char> = flat
        .iter()
        .collect::<String>()
        .to_lowercase()
        .chars()
        .collect();
    let wanted: Vec<char> = query.to_lowercase().chars().collect();
    let piece = |from: usize, to: usize| -> String {
        flat[from.min(flat.len())..to.min(flat.len())]
            .iter()
            .collect()
    };
    let found = if wanted.is_empty() {
        Some(0)
    } else {
        lowered
            .windows(wanted.len())
            .position(|w| w == wanted.as_slice())
    };
    let Some(at) = found else {
        return escape(&piece(0, EXCERPT_AFTER));
    };
    let start = at.saturating_sub(EXCERPT_BEFORE);
    let ellipsis = if start > 0 { "…" } else { "" };
    let query_length = query.chars().count();
    let matched = piece(at, at + query_length);
    let after = piece(at + query_length, at + query_length + EXCERPT_AFTER);
    format!(
        "{}<b>{}</b>{}",
        escape(&format!("{ellipsis}{}", piece(start, at))),
        escape(&matched),
        escape(&after)
    )
}

#[cfg(test)]
mod goldens;

#[cfg(test)]
mod dressing;
