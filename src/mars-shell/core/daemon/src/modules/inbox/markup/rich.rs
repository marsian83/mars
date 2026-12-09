use std::borrow::Cow;
use std::fmt::Write;

use super::super::look::{self, Piece};
use super::super::web_addresses;
use super::escape;
use super::names::{Named, Names};
use crate::util::py;

const QUOTE_BAR: &str = "<font color=\"#73808080\">\u{258e}</font> ";
const BULLET: &str = "\u{2022} ";
const QUOTE_MARK: &str = "&gt;";
const MARK_TAGS: [(char, &str); 3] = [('*', "b"), ('_', "i"), ('~', "s")];
const UNPAIRED_TAGS: [&str; 2] = ["a", "img"];
const EMOJI_PIXELS: u32 = 18;
const PICTURE_TAG: &str = "<img ";
const CODE_MARK: char = '`';
const THIN_SPACE: char = '\u{2009}';

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Marks {
    Kept,
    Plain,
}

pub(super) fn inline(text: &str, mentions: &Names, marks: Marks) -> String {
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
            Named::Link { words, address } if super::super::bubble::linkable(address) => {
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

pub(super) fn nests(made: &str) -> bool {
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

pub(crate) fn with_spaces_kept(made: &str) -> String {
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
