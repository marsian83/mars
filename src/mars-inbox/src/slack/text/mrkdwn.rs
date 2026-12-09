use super::names::{MENTION_WORDS, Names};
use super::read::Read;
use crate::slack::emoji;

pub(in crate::slack) fn read_mrkdwn(text: &str, names: &dyn Names) -> Read {
    let mut read = Read::default();
    let mut code = false;
    let mut at = 0;
    let bytes = text.as_bytes();
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with("```") {
            code = !code;
            read.text.push_str("```");
            at += 3;
            continue;
        }
        match bytes[at] {
            b'`' => {
                code = !code;
                read.text.push('`');
                at += 1;
            }
            b'<' if rest.contains('>') => {
                let end = rest.find('>').unwrap_or(rest.len());
                entity(&rest[1..end], names, &mut read);
                at += end + 1;
            }
            b'&' => {
                let (character, len) = unescape_at(rest);
                read.text.push(character);
                at += len;
            }
            b':' if !code => match emoji_at(rest, names) {
                Some((Shortcode::Character(character), len)) => {
                    read.text.push_str(character);
                    at += len;
                }
                Some((Shortcode::Custom(name), len)) => {
                    read.custom(name);
                    at += len;
                }
                None => {
                    read.text.push(':');
                    at += 1;
                }
            },
            _ => {
                let character = rest.chars().next().unwrap_or_default();
                read.text.push(character);
                at += character.len_utf8();
            }
        }
    }
    read
}

fn unescape_at(rest: &str) -> (char, usize) {
    for (entity, character) in [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>')] {
        if rest.starts_with(entity) {
            return (character, entity.len());
        }
    }
    ('&', 1)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn entity(inner: &str, names: &dyn Names, read: &mut Read) {
    let (target, label) = match inner.split_once('|') {
        Some((target, label)) => (target, Some(unescape(label))),
        None => (inner, None),
    };
    if let Some(id) = target.strip_prefix('@') {
        let name = names.person(id).or(label).unwrap_or_else(|| id.to_string());
        read.mention('@', name.trim_start_matches('@'), id);
    } else if let Some(id) = target.strip_prefix('#') {
        let name = label
            .or_else(|| names.channel(id))
            .unwrap_or_else(|| id.to_string());
        read.mention('#', &name, id);
    } else if let Some(special) = target.strip_prefix('!') {
        special_entity(special, label, read);
    } else {
        link_entity(target, label, read);
    }
}

fn special_entity(special: &str, label: Option<String>, read: &mut Read) {
    if let Some(group) = special.strip_prefix("subteam^") {
        let name = label.unwrap_or_else(|| group.to_string());
        read.mention('@', name.trim_start_matches('@'), group);
    } else if let Some(word) = MENTION_WORDS.iter().find(|w| special == **w) {
        read.mention('@', word, &format!("!{word}"));
    } else if let Some(label) = label {
        read.text.push_str(&label);
    }
}

fn link_entity(target: &str, label: Option<String>, read: &mut Read) {
    let url = unescape(target);
    let bare = url.strip_prefix("mailto:").unwrap_or(&url);
    match label {
        Some(words) if words != url && words != bare && !words.is_empty() => {
            read.text.push_str(&words);
            read.links.push((words, url));
        }
        _ => read
            .text
            .push_str(url.strip_prefix("mailto:").unwrap_or(&url)),
    }
}

enum Shortcode<'a> {
    Character(&'static str),
    Custom(&'a str),
}

fn emoji_at<'a>(rest: &'a str, names: &dyn Names) -> Option<(Shortcode<'a>, usize)> {
    let body = &rest[1..];
    let len = body.find(|c: char| !(c.is_ascii_alphanumeric() || "_+-'".contains(c)))?;
    if len == 0 || !body[len..].starts_with(':') {
        return None;
    }
    let name = &body[..len];
    let mut used = len + 2;
    let mut full = name.to_string();
    if let Some(tone) = body[len + 1..].strip_prefix(":skin-tone-")
        && let Some(n) = tone.chars().next().filter(|c| ('2'..='6').contains(c))
        && tone[1..].starts_with(':')
    {
        full = format!("{name}::skin-tone-{n}");
        used += ":skin-tone-N:".len();
    }
    if names.custom(name) {
        return Some((Shortcode::Custom(name), len + 2));
    }
    let character = emoji::character(&full).or_else(|| emoji::character(name))?;
    let used = if emoji::character(&full).is_some() {
        used
    } else {
        len + 2
    };
    Some((Shortcode::Character(character), used))
}
