//! What is sent as Slack's rich text, where a method takes only blocks (a scheduled
//! message is a draft, and drafts are blocks): the mrkdwn `text::write` makes, as one
//! `rich_text` block. Lines go into sections, "> " lines into quotes, "- " lines into a
//! bulleted list, ``` into preformatted; within a line `*bold*`, `_italic_`, `~strike~` and
//! `` `code` ``, people, channels, @here, groups, links and `:emoji:` become their elements.

use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
}

impl Style {
    fn with(mut self, marker: char) -> Style {
        match marker {
            '*' => self.bold = true,
            '_' => self.italic = true,
            '~' => self.strike = true,
            _ => self.code = true,
        }
        self
    }

    fn as_json(self) -> Option<Value> {
        let mut style = Map::new();
        for (on, name) in [
            (self.bold, "bold"),
            (self.italic, "italic"),
            (self.strike, "strike"),
            (self.code, "code"),
        ] {
            if on {
                style.insert(name.into(), Value::Bool(true));
            }
        }
        (!style.is_empty()).then_some(Value::Object(style))
    }
}

/// mrkdwn (as `text::write` makes it) as one `rich_text` block.
pub fn blocks(mrkdwn: &str) -> Value {
    let mut parts: Vec<Value> = Vec::new();
    let mut section: Vec<&str> = Vec::new();
    let mut quote: Vec<&str> = Vec::new();
    let mut list: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let flush = |parts: &mut Vec<Value>,
                 section: &mut Vec<&str>,
                 quote: &mut Vec<&str>,
                 list: &mut Vec<&str>| {
        if !section.is_empty() {
            parts.push(
                json!({"type": "rich_text_section", "elements": inline(&section.join("\n"))}),
            );
            section.clear();
        }
        if !quote.is_empty() {
            parts.push(json!({"type": "rich_text_quote", "elements": inline(&quote.join("\n"))}));
            quote.clear();
        }
        if !list.is_empty() {
            let items: Vec<Value> = list
                .iter()
                .map(|item| json!({"type": "rich_text_section", "elements": inline(item)}))
                .collect();
            parts.push(json!({"type": "rich_text_list", "style": "bullet", "indent": 0, "elements": items}));
            list.clear();
        }
    };
    for line in mrkdwn.split('\n') {
        if let Some(lines) = code.as_mut() {
            if line.trim_end() == "```" {
                let words = unescape(&lines.join("\n"));
                parts.push(json!({"type": "rich_text_preformatted", "elements": [{"type": "text", "text": words}]}));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if line.trim_end() == "```" {
            flush(&mut parts, &mut section, &mut quote, &mut list);
            code = Some(Vec::new());
        } else if let Some(quoted) = line.strip_prefix("&gt; ") {
            if !section.is_empty() || !list.is_empty() {
                flush(&mut parts, &mut section, &mut quote, &mut list);
            }
            quote.push(quoted);
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("• ")) {
            if !section.is_empty() || !quote.is_empty() {
                flush(&mut parts, &mut section, &mut quote, &mut list);
            }
            list.push(item);
        } else {
            if !quote.is_empty() || !list.is_empty() {
                flush(&mut parts, &mut section, &mut quote, &mut list);
            }
            section.push(line);
        }
    }
    if let Some(lines) = code {
        section.push("```");
        section.extend(lines);
    }
    flush(&mut parts, &mut section, &mut quote, &mut list);
    json!([{"type": "rich_text", "elements": parts}])
}

/// `&amp;`, `&lt;`, `&gt;` as the characters.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Where the marker that opens at `at` (just past it) closes, in `line`.
fn closing(line: &str, at: usize, marker: char) -> Option<usize> {
    let rest = &line[at..];
    if rest.starts_with(char::is_whitespace) || rest.starts_with(marker) {
        return None;
    }
    let mut from = 0;
    while let Some(found) = rest[from..].find(marker) {
        let end = from + found;
        let before = rest[..end].chars().next_back();
        let after = rest[end + marker.len_utf8()..].chars().next();
        if before.is_some_and(|c| !c.is_whitespace()) && after.is_none_or(|c| !c.is_alphanumeric())
        {
            return Some(at + end);
        }
        from = end + marker.len_utf8();
    }
    None
}

/// One line (or a run of them) as rich text elements.
fn inline(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    styled(text, Style::default(), &mut out);
    out
}

fn push_text(out: &mut Vec<Value>, words: &str, style: Style) {
    if words.is_empty() {
        return;
    }
    let words = unescape(words);
    if let Some(last) = out.last_mut()
        && last["type"] == "text"
        && last.get("style").cloned() == style.as_json()
        && let Some(was) = last["text"].as_str()
    {
        last["text"] = Value::String(format!("{was}{words}"));
        return;
    }
    let mut element = json!({"type": "text", "text": words});
    if let Some(style) = style.as_json() {
        element["style"] = style;
    }
    out.push(element);
}

fn with_style(mut element: Value, style: Style) -> Value {
    if let Some(style) = style.as_json() {
        element["style"] = style;
    }
    element
}

/// What a Slack `<…>` names, as its element.
fn entity(inner: &str, style: Style) -> Option<Value> {
    let (target, label) = inner
        .split_once('|')
        .map_or((inner, None), |(t, l)| (t, Some(l)));
    let element = if let Some(user) = target.strip_prefix('@') {
        json!({"type": "user", "user_id": user})
    } else if let Some(channel) = target.strip_prefix('#') {
        json!({"type": "channel", "channel_id": channel})
    } else if let Some(group) = target.strip_prefix("!subteam^") {
        json!({"type": "usergroup", "usergroup_id": group})
    } else if let Some(range) = target.strip_prefix('!') {
        json!({"type": "broadcast", "range": range})
    } else if target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("mailto:")
    {
        match label {
            Some(words) => {
                json!({"type": "link", "url": unescape(target), "text": unescape(words)})
            }
            None => json!({"type": "link", "url": unescape(target)}),
        }
    } else {
        return None;
    };
    Some(with_style(element, style))
}

fn styled(text: &str, style: Style, out: &mut Vec<Value>) {
    let mut plain_from = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let character = rest.chars().next().unwrap_or_default();
        let starts_word = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        if character == '<'
            && let Some(len) = rest.find('>')
            && let Some(element) = entity(&rest[1..len], style)
        {
            push_text(out, &text[plain_from..at], style);
            out.push(element);
            at += len + 1;
            plain_from = at;
            continue;
        }
        if !style.code
            && starts_word
            && (rest.starts_with("https://") || rest.starts_with("http://"))
        {
            let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let url = rest[..len].trim_end_matches(['.', ',', ')', '!', '?']);
            push_text(out, &text[plain_from..at], style);
            out.push(with_style(
                json!({"type": "link", "url": unescape(url)}),
                style,
            ));
            at += url.len();
            plain_from = at;
            continue;
        }
        if !style.code
            && character == ':'
            && let Some(len) = rest[1..].find(':')
            && len > 0
            && rest[1..1 + len]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'))
            && rest[1..1 + len].chars().any(|c| c.is_ascii_alphabetic())
        {
            push_text(out, &text[plain_from..at], style);
            out.push(with_style(
                json!({"type": "emoji", "name": &rest[1..1 + len]}),
                style,
            ));
            at += len + 2;
            plain_from = at;
            continue;
        }
        if matches!(character, '*' | '_' | '~' | '`')
            && starts_word
            && (!style.code || character == '`')
            && let Some(end) = closing(text, at + 1, character)
        {
            push_text(out, &text[plain_from..at], style);
            let inner = &text[at + 1..end];
            if character == '`' {
                push_text(out, inner, style.with('`'));
            } else {
                styled(inner, style.with(character), out);
            }
            at = end + 1;
            plain_from = at;
            continue;
        }
        at += character.len_utf8();
    }
    push_text(out, &text[plain_from..], style);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elements(mrkdwn: &str) -> Value {
        blocks(mrkdwn)[0]["elements"].clone()
    }

    #[test]
    fn marks_and_names_become_elements() {
        let got =
            elements("hi *there* <@U1>, see <#C1|general> &amp; <https://x.io|this> :tada: `a*b`");
        assert_eq!(
            got[0]["elements"],
            json!([
                {"type": "text", "text": "hi "},
                {"type": "text", "text": "there", "style": {"bold": true}},
                {"type": "text", "text": " "},
                {"type": "user", "user_id": "U1"},
                {"type": "text", "text": ", see "},
                {"type": "channel", "channel_id": "C1"},
                {"type": "text", "text": " & "},
                {"type": "link", "url": "https://x.io", "text": "this"},
                {"type": "text", "text": " "},
                {"type": "emoji", "name": "tada"},
                {"type": "text", "text": " "},
                {"type": "text", "text": "a*b", "style": {"code": true}},
            ])
        );
    }

    #[test]
    fn nested_marks_broadcasts_groups_and_bare_links() {
        let got = elements(
            "*bold _both_* <!here> <!subteam^S1> at https://a.io/x. 2*3*4 snake_case_name",
        );
        assert_eq!(
            got[0]["elements"][0],
            json!({"type": "text", "text": "bold ", "style": {"bold": true}})
        );
        assert_eq!(
            got[0]["elements"][1],
            json!({"type": "text", "text": "both", "style": {"bold": true, "italic": true}})
        );
        assert!(
            got[0]["elements"]
                .as_array()
                .unwrap()
                .contains(&json!({"type": "broadcast", "range": "here"}))
        );
        assert!(
            got[0]["elements"]
                .as_array()
                .unwrap()
                .contains(&json!({"type": "usergroup", "usergroup_id": "S1"}))
        );
        assert!(
            got[0]["elements"]
                .as_array()
                .unwrap()
                .contains(&json!({"type": "link", "url": "https://a.io/x"}))
        );
        assert_eq!(
            got[0]["elements"].as_array().unwrap().last().unwrap(),
            &json!({"type": "text", "text": ". 2*3*4 snake_case_name"})
        );
    }

    #[test]
    fn quotes_lists_and_code_are_their_own_parts() {
        let got = elements(
            "first\nsecond\n&gt; quoted\n- one\n- two\n```\nlet a = &lt;b&gt;;\n```\nlast",
        );
        let kinds: Vec<&str> = got
            .as_array()
            .unwrap()
            .iter()
            .map(|part| part["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "rich_text_section",
                "rich_text_quote",
                "rich_text_list",
                "rich_text_preformatted",
                "rich_text_section"
            ]
        );
        assert_eq!(got[0]["elements"][0]["text"], "first\nsecond");
        assert_eq!(got[2]["elements"].as_array().unwrap().len(), 2);
        assert_eq!(got[3]["elements"][0]["text"], "let a = <b>;");
    }
}
