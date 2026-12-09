use std::fmt::Write;

use serde_json::{Map, Value};

use super::look;

mod decorations;
mod emoji;
mod excerpt;
mod names;
mod one_time_code;
mod rich;

use decorations::Dressing;
pub(super) use decorations::custom_emoji;
pub(super) use emoji::{big, emoji_style};
pub(super) use excerpt::excerpt;
use names::Names;
pub(super) use one_time_code::one_time_code;
pub(super) use rich::with_spaces_kept;
use rich::{Marks, inline, nests};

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

#[cfg(test)]
mod goldens;

#[cfg(test)]
mod dressing;
