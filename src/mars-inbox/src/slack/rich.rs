use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Default, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the four marks Slack's style object has, each on or off"
)]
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

pub(super) fn blocks(mrkdwn: &str) -> Value {
    let mut draft = Draft::default();
    let mut code: Option<Vec<&str>> = None;
    for line in mrkdwn.split('\n') {
        if let Some(lines) = code.as_mut() {
            if line.trim_end() == "```" {
                draft.preformatted(lines);
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if line.trim_end() == "```" {
            draft.flush();
            code = Some(Vec::new());
        } else {
            draft.line(line);
        }
    }
    if let Some(lines) = code {
        draft.section.push("```");
        draft.section.extend(lines);
    }
    draft.flush();
    json!([{"type": "rich_text", "elements": draft.parts}])
}

#[derive(Default)]
struct Draft<'a> {
    parts: Vec<Value>,
    section: Vec<&'a str>,
    quote: Vec<&'a str>,
    list: Vec<&'a str>,
}

impl<'a> Draft<'a> {
    fn line(&mut self, line: &'a str) {
        if let Some(quoted) = line.strip_prefix("&gt; ") {
            if !self.section.is_empty() || !self.list.is_empty() {
                self.flush();
            }
            self.quote.push(quoted);
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("• ")) {
            if !self.section.is_empty() || !self.quote.is_empty() {
                self.flush();
            }
            self.list.push(item);
        } else {
            if !self.quote.is_empty() || !self.list.is_empty() {
                self.flush();
            }
            self.section.push(line);
        }
    }

    fn preformatted(&mut self, lines: &[&str]) {
        let words = unescape(&lines.join("\n"));
        self.parts.push(
            json!({"type": "rich_text_preformatted", "elements": [{"type": "text", "text": words}]}),
        );
    }

    fn flush(&mut self) {
        if !self.section.is_empty() {
            self.parts.push(
                json!({"type": "rich_text_section", "elements": inline(&self.section.join("\n"))}),
            );
            self.section.clear();
        }
        if !self.quote.is_empty() {
            self.parts.push(
                json!({"type": "rich_text_quote", "elements": inline(&self.quote.join("\n"))}),
            );
            self.quote.clear();
        }
        if !self.list.is_empty() {
            let items: Vec<Value> = self
                .list
                .iter()
                .map(|item| json!({"type": "rich_text_section", "elements": inline(item)}))
                .collect();
            self.parts.push(
                json!({"type": "rich_text_list", "style": "bullet", "indent": 0, "elements": items}),
            );
            self.list.clear();
        }
    }
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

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

fn starts_word(text: &str, at: usize) -> bool {
    text[..at]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric())
}

struct Cursor<'a> {
    text: &'a str,
    at: usize,
    plain_from: usize,
}

impl Cursor<'_> {
    fn plain(&self) -> &str {
        &self.text[self.plain_from..self.at]
    }

    fn skip_to(&mut self, at: usize) {
        self.at = at;
        self.plain_from = at;
    }
}

fn styled(text: &str, style: Style, out: &mut Vec<Value>) {
    let mut cursor = Cursor {
        text,
        at: 0,
        plain_from: 0,
    };
    while cursor.at < text.len() {
        let rest = &text[cursor.at..];
        let character = rest.chars().next().unwrap_or_default();
        let found = entity_element(&mut cursor, rest, character, style, out)
            || bare_link(&mut cursor, rest, style, out)
            || emoji_element(&mut cursor, rest, character, style, out)
            || marked_run(&mut cursor, character, style, out);
        if !found {
            cursor.at += character.len_utf8();
        }
    }
    push_text(out, &text[cursor.plain_from..], style);
}

fn entity_element(
    cursor: &mut Cursor<'_>,
    rest: &str,
    character: char,
    style: Style,
    out: &mut Vec<Value>,
) -> bool {
    if character == '<'
        && let Some(len) = rest.find('>')
        && let Some(element) = entity(&rest[1..len], style)
    {
        push_text(out, cursor.plain(), style);
        out.push(element);
        cursor.skip_to(cursor.at + len + 1);
        return true;
    }
    false
}

fn bare_link(cursor: &mut Cursor<'_>, rest: &str, style: Style, out: &mut Vec<Value>) -> bool {
    if !style.code
        && starts_word(cursor.text, cursor.at)
        && (rest.starts_with("https://") || rest.starts_with("http://"))
    {
        let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let url = rest[..len].trim_end_matches(['.', ',', ')', '!', '?']);
        push_text(out, cursor.plain(), style);
        out.push(with_style(
            json!({"type": "link", "url": unescape(url)}),
            style,
        ));
        cursor.skip_to(cursor.at + url.len());
        return true;
    }
    false
}

fn emoji_element(
    cursor: &mut Cursor<'_>,
    rest: &str,
    character: char,
    style: Style,
    out: &mut Vec<Value>,
) -> bool {
    if !style.code
        && character == ':'
        && let Some(len) = rest[1..].find(':')
        && len > 0
        && rest[1..=len]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'))
        && rest[1..=len].chars().any(|c| c.is_ascii_alphabetic())
    {
        push_text(out, cursor.plain(), style);
        out.push(with_style(
            json!({"type": "emoji", "name": &rest[1..=len]}),
            style,
        ));
        cursor.skip_to(cursor.at + len + 2);
        return true;
    }
    false
}

fn marked_run(
    cursor: &mut Cursor<'_>,
    character: char,
    style: Style,
    out: &mut Vec<Value>,
) -> bool {
    let at = cursor.at;
    if matches!(character, '*' | '_' | '~' | '`')
        && starts_word(cursor.text, at)
        && (!style.code || character == '`')
        && let Some(end) = closing(cursor.text, at + 1, character)
    {
        push_text(out, cursor.plain(), style);
        let inner = &cursor.text[at + 1..end];
        if character == '`' {
            push_text(out, inner, style.with('`'));
        } else {
            styled(inner, style.with(character), out);
        }
        cursor.skip_to(end + 1);
        return true;
    }
    false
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
