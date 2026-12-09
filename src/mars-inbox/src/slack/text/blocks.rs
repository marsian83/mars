use std::collections::HashMap;

use serde_json::Value;

use super::names::Names;
use super::read::Read;
use crate::slack::emoji;

#[derive(Default)]
pub(super) struct Labels(HashMap<String, String>);

impl Labels {
    pub(super) fn of(text: &str) -> Labels {
        let mut found = HashMap::new();
        let mut rest = text;
        while let Some(start) = rest.find('<') {
            let Some(len) = rest[start..].find('>') else {
                break;
            };
            let inner = &rest[start + 1..start + len];
            if let Some((target, label)) = inner.split_once('|') {
                let id = target
                    .trim_start_matches("!subteam^")
                    .trim_start_matches(['#', '@']);
                found.insert(id.to_string(), label.trim_start_matches('@').to_string());
            }
            rest = &rest[start + len + 1..];
        }
        Labels(found)
    }
}

pub(super) fn read_blocks(blocks: &[Value], names: &dyn Names, labels: &Labels) -> Option<Read> {
    let mut read = Read::default();
    let mut any = false;
    for block in blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("rich_text"))
    {
        any = true;
        for element in children(block) {
            rich(element, names, labels, &mut read);
        }
    }
    if !any {
        return None;
    }
    read.text = read.text.trim_end_matches('\n').to_string();
    Some(read)
}

fn children(element: &Value) -> impl Iterator<Item = &Value> {
    element
        .get("elements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn on_new_line(read: &mut Read) {
    if !read.text.is_empty() && !read.text.ends_with('\n') {
        read.text.push('\n');
    }
}

fn rich(element: &Value, names: &dyn Names, labels: &Labels, read: &mut Read) {
    let kind = element
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match kind {
        "rich_text_section" => {
            for inline in children(element) {
                inline_element(inline, names, labels, read, false);
            }
        }
        "rich_text_list" => list(element, names, labels, read),
        "rich_text_preformatted" => preformatted(element, names, labels, read),
        "rich_text_quote" => quote(element, names, labels, read),
        _ => {}
    }
}

fn list(element: &Value, names: &dyn Names, labels: &Labels, read: &mut Read) {
    on_new_line(read);
    let ordered = element.get("style").and_then(Value::as_str) == Some("ordered");
    let number = |key: &str| {
        element
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    };
    let indent = number("indent");
    let offset = number("offset");
    for (i, item) in children(element).enumerate() {
        read.text.push_str(&"  ".repeat(indent));
        if ordered {
            read.text
                .extend([(offset + i + 1).to_string(), ". ".to_string()]);
        } else {
            read.text.push_str("- ");
        }
        for inline in children(item) {
            inline_element(inline, names, labels, read, false);
        }
        read.text.push('\n');
    }
}

fn preformatted(element: &Value, names: &dyn Names, labels: &Labels, read: &mut Read) {
    on_new_line(read);
    read.text.push_str("```\n");
    for inline in children(element) {
        inline_element(inline, names, labels, read, true);
    }
    if !read.text.ends_with('\n') {
        read.text.push('\n');
    }
    read.text.push_str("```\n");
}

fn quote(element: &Value, names: &dyn Names, labels: &Labels, read: &mut Read) {
    on_new_line(read);
    let mut inner = Read::default();
    for inline in children(element) {
        inline_element(inline, names, labels, &mut inner, false);
    }
    for line in inner.text.trim_end_matches('\n').split('\n') {
        read.text.push_str("> ");
        read.text.push_str(line);
        read.text.push('\n');
    }
    read.mentions.extend(inner.mentions);
    read.mention_ids.extend(inner.mention_ids);
    read.links.extend(inner.links);
    for name in inner.emoji {
        if !read.emoji.contains(&name) {
            read.emoji.push(name);
        }
    }
}

fn marked(words: &str, style: Option<&Value>) -> String {
    let on = |key: &str| {
        style
            .and_then(|s| s.get(key))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let marks: String = [
        ("code", '`'),
        ("bold", '*'),
        ("italic", '_'),
        ("strike", '~'),
    ]
    .iter()
    .filter(|(key, _)| on(key))
    .map(|(_, mark)| *mark)
    .collect();
    if marks.is_empty() {
        return words.to_string();
    }
    let closing: String = marks.chars().rev().collect();
    let lines: Vec<String> = words
        .split('\n')
        .map(|line| {
            let core = line.trim();
            if core.is_empty() {
                return line.to_string();
            }
            let start = line.find(core).unwrap_or(0);
            format!(
                "{}{marks}{core}{closing}{}",
                &line[..start],
                &line[start + core.len()..]
            )
        })
        .collect();
    lines.join("\n")
}

fn inline_element(
    element: &Value,
    names: &dyn Names,
    labels: &Labels,
    read: &mut Read,
    code: bool,
) {
    let field = |key: &str| element.get(key).and_then(Value::as_str).unwrap_or_default();
    let style = element.get("style");
    match field("type") {
        "text" if code => read.text.push_str(field("text")),
        "text" => read.text.push_str(&marked(field("text"), style)),
        "link" => {
            let url = field("url");
            let words = field("text");
            if words.is_empty() || words == url {
                read.text.push_str(url);
            } else {
                read.text.push_str(&marked(words, style));
                read.links.push((words.to_string(), url.to_string()));
            }
        }
        "user" => {
            let id = field("user_id");
            let name = names.person(id).unwrap_or_else(|| id.to_string());
            read.mention('@', &name, id);
        }
        "usergroup" => {
            let id = field("usergroup_id");
            let name = labels.0.get(id).cloned().unwrap_or_else(|| id.to_string());
            read.mention('@', &name, id);
        }
        "channel" => {
            let id = field("channel_id");
            let name = names
                .channel(id)
                .or_else(|| labels.0.get(id).cloned())
                .unwrap_or_else(|| id.to_string());
            read.mention('#', &name, id);
        }
        "broadcast" => {
            let range = field("range");
            read.mention('@', range, &format!("!{range}"));
        }
        "emoji" => emoji_element(element, names, read),
        "date" => read.text.push_str(field("fallback")),
        "color" => read.text.push_str(field("value")),
        _ => read.text.push_str(field("text")),
    }
}

fn emoji_element(element: &Value, names: &dyn Names, read: &mut Read) {
    let field = |key: &str| element.get(key).and_then(Value::as_str).unwrap_or_default();
    let name = field("name");
    let tone = element.get("skin_tone").and_then(Value::as_u64);
    let toned = tone.map(|n| format!("{name}::skin-tone-{n}"));
    let character = toned
        .as_deref()
        .and_then(emoji::character)
        .or_else(|| emoji::character(name))
        .map(str::to_string)
        .or_else(|| unicode(field("unicode")));
    match character {
        Some(character) if !names.custom(name) => read.text.push_str(&character),
        _ if names.custom(name) => read.custom(name),
        _ => {
            read.text.push(':');
            read.text.push_str(name);
            read.text.push(':');
        }
    }
}

fn unicode(hex: &str) -> Option<String> {
    if hex.is_empty() {
        return None;
    }
    hex.split('-')
        .map(|part| u32::from_str_radix(part, 16).ok().and_then(char::from_u32))
        .collect()
}
