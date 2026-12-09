//! Slack's formatting to the marks the shell draws, and back.
//!
//! A message is read from its `blocks` (rich_text) when it has them, else from its `text`
//! (mrkdwn). Bold, italic, struck and code are the same characters both ways (`*`, `_`,
//! `~`, `` ` ``); what differs is Slack's `<…>`: people, channels, @here and links, which read
//! as "@Alice", "#general", "@here" and the link's words (set apart by `mentions` and
//! `links`), and `:name:` emoji, which read as the character (a workspace's own stay
//! ":name:", listed in `emoji`).

use std::collections::HashMap;

use serde_json::Value;

use super::emoji;

/// What a message's text names: people, channels, the workspace's emoji.
pub trait Names {
    fn person(&self, id: &str) -> Option<String>;
    fn channel(&self, id: &str) -> Option<String>;
    /// A workspace emoji by that name (not one of the standard ones).
    fn custom(&self, name: &str) -> bool;
}

/// A text as the shell shows it.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Read {
    pub text: String,
    /// Whom it names, as they read after their sign ("Alice" for "@Alice", "general" for
    /// "#general", "here"), and in the same order their ids ("U…", "C…", "!here", "S…").
    pub mentions: Vec<String>,
    pub mention_ids: Vec<String>,
    /// Named links: (the words in `text`, the address).
    pub links: Vec<(String, String)>,
    /// The workspace's own emoji it uses, by name.
    pub emoji: Vec<String>,
}

impl Read {
    fn mention(&mut self, sign: char, name: &str, id: &str) {
        self.text.push(sign);
        self.text.push_str(name);
        self.mentions.push(name.to_string());
        self.mention_ids.push(id.to_string());
    }

    fn custom(&mut self, name: &str) {
        self.text.push(':');
        self.text.push_str(name);
        self.text.push(':');
        if !self.emoji.iter().any(|e| e == name) {
            self.emoji.push(name.to_string());
        }
    }
}

/// A message (its JSON) as it reads: from its rich text where it has some, else its mrkdwn.
pub fn read_message(message: &Value, names: &dyn Names) -> Read {
    let text = message
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let labels = Labels::of(text);
    if let Some(blocks) = message.get("blocks").and_then(Value::as_array)
        && let Some(read) = read_blocks(blocks, names, &labels)
        && !read.text.trim().is_empty()
    {
        return read;
    }
    read_mrkdwn(text, names)
}

/// The names Slack wrote into a text beside the ids (`<!subteam^S1|@eng>`, `<#C1|general>`),
/// for blocks that give only the id.
#[derive(Default)]
struct Labels(HashMap<String, String>);

impl Labels {
    fn of(text: &str) -> Labels {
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

/// mrkdwn as it reads.
pub fn read_mrkdwn(text: &str, names: &dyn Names) -> Read {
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

/// `&amp;`, `&lt;`, `&gt;` as their characters (Slack escapes only those); any other `&` as it is.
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

/// One `<…>`: a person, a channel, a special mention, a date, or a link.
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
        if let Some(group) = special.strip_prefix("subteam^") {
            let name = label.unwrap_or_else(|| group.to_string());
            read.mention('@', name.trim_start_matches('@'), group);
        } else if let Some(word) = ["here", "channel", "everyone"]
            .iter()
            .find(|w| special == **w)
        {
            read.mention('@', word, &format!("!{word}"));
        } else if let Some(label) = label {
            // a date (`!date^…|fallback`) and the like: its words
            read.text.push_str(&label);
        }
    } else {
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
}

enum Shortcode<'a> {
    Character(&'static str),
    Custom(&'a str),
}

/// `:name:` (and `:name::skin-tone-N:`) at the start of `rest`, if it names an emoji.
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

/// Rich text blocks as they read; None when there are none (an app's layout blocks only).
fn read_blocks(blocks: &[Value], names: &dyn Names, labels: &Labels) -> Option<Read> {
    let mut read = Read::default();
    let mut any = false;
    for block in blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("rich_text"))
    {
        any = true;
        for element in block
            .get("elements")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            rich(element, names, labels, &mut read);
        }
    }
    if !any {
        return None;
    }
    read.text = read.text.trim_end_matches('\n').to_string();
    Some(read)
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
    let children = || {
        element
            .get("elements")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    match kind {
        "rich_text_section" => {
            for inline in children() {
                inline_element(inline, names, labels, read, false);
            }
        }
        "rich_text_list" => {
            on_new_line(read);
            let ordered = element.get("style").and_then(Value::as_str) == Some("ordered");
            let indent = element.get("indent").and_then(Value::as_u64).unwrap_or(0) as usize;
            let offset = element.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            for (i, item) in children().enumerate() {
                read.text.push_str(&"  ".repeat(indent));
                if ordered {
                    read.text.push_str(&format!("{}. ", offset + i + 1));
                } else {
                    read.text.push_str("- ");
                }
                for inline in item
                    .get("elements")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    inline_element(inline, names, labels, read, false);
                }
                read.text.push('\n');
            }
        }
        "rich_text_preformatted" => {
            on_new_line(read);
            read.text.push_str("```\n");
            for inline in children() {
                inline_element(inline, names, labels, read, true);
            }
            if !read.text.ends_with('\n') {
                read.text.push('\n');
            }
            read.text.push_str("```\n");
        }
        "rich_text_quote" => {
            on_new_line(read);
            let mut inner = Read::default();
            for inline in children() {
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
        _ => {}
    }
}

/// Words with their marks around them, each line on its own: "*a b*", never "*a *".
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
        "emoji" => {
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
        "date" => read.text.push_str(field("fallback")),
        "color" => read.text.push_str(field("value")),
        _ => read.text.push_str(field("text")),
    }
}

/// "1f44d-1f3fc" as its characters.
fn unicode(hex: &str) -> Option<String> {
    if hex.is_empty() {
        return None;
    }
    hex.split('-')
        .map(|part| u32::from_str_radix(part, 16).ok().and_then(char::from_u32))
        .collect()
}

/// What a channel's name or id is, for what's sent: `#name` and `#C…` become Slack's link
/// to it when they are one of the workspace's.
pub trait Channels {
    /// The id of the channel by this name, if it is one.
    fn by_name(&self, name: &str) -> Option<String>;
    fn is_channel(&self, id: &str) -> bool;
}

/// Is `id` written like a Slack id: a letter, then capitals and digits.
fn slack_id(id: &str, first: &[char]) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| first.contains(&c))
        && id.len() >= 2
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// What the shell sends, as mrkdwn: `&`, `<`, `>` escaped; a mention as the shell writes it
/// ("@" and the id: "@U…", "@!here", "@S…") and "@here", "@channel", "@everyone" as Slack's,
/// "@all" as "@channel";
/// "#C…" and "#name" of the workspace's channels as links to them. Code is left as typed.
pub fn write(text: &str, channels: &dyn Channels) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut code = false;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with("```") {
            code = !code;
            out.push_str("```");
            at += 3;
            continue;
        }
        let character = rest.chars().next().unwrap_or_default();
        let starts_word = out.chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let word_len = |from: usize| {
            rest[from..]
                .find(|c: char| {
                    !(c.is_alphanumeric() || c == '!' || c == '_' || c == '-' || c == '.')
                })
                .unwrap_or(rest.len() - from)
        };
        match character {
            '`' => {
                code = !code;
                out.push('`');
                at += 1;
            }
            '&' => {
                out.push_str("&amp;");
                at += 1;
            }
            '<' => {
                out.push_str("&lt;");
                at += 1;
            }
            '>' => {
                out.push_str("&gt;");
                at += 1;
            }
            '@' if !code && starts_word => {
                let len = word_len(1);
                let word = rest[1..1 + len].trim_end_matches(['.', '-', '_']);
                let special = word.strip_prefix('!').unwrap_or(word);
                if ["here", "channel", "everyone"].contains(&special) {
                    out.push_str(&format!("<!{special}>"));
                } else if special == "all" {
                    out.push_str("<!channel>");
                } else if slack_id(word, &['U', 'W']) {
                    out.push_str(&format!("<@{word}>"));
                } else if slack_id(word, &['S']) {
                    out.push_str(&format!("<!subteam^{word}>"));
                } else {
                    out.push('@');
                    out.push_str(word);
                }
                at += 1 + word.len();
            }
            '#' if !code && starts_word => {
                let len = word_len(1);
                let word = rest[1..1 + len].trim_end_matches(['.', '!']);
                if slack_id(word, &['C', 'G']) && channels.is_channel(word) {
                    out.push_str(&format!("<#{word}>"));
                } else if let Some(id) =
                    (!word.is_empty()).then(|| channels.by_name(word)).flatten()
                {
                    out.push_str(&format!("<#{id}|{word}>"));
                } else {
                    out.push('#');
                    out.push_str(word);
                }
                at += 1 + word.len();
            }
            _ => {
                out.push(character);
                at += character.len_utf8();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    struct Known;

    impl Names for Known {
        fn person(&self, id: &str) -> Option<String> {
            match id {
                "U1" => Some("Alice".into()),
                "U2" => Some("Frank Brown".into()),
                _ => None,
            }
        }
        fn channel(&self, id: &str) -> Option<String> {
            (id == "C1").then(|| "general".into())
        }
        fn custom(&self, name: &str) -> bool {
            name == "partyparrot"
        }
    }

    impl Channels for Known {
        fn by_name(&self, name: &str) -> Option<String> {
            (name == "general").then(|| "C1".into())
        }
        fn is_channel(&self, id: &str) -> bool {
            id == "C1"
        }
    }

    #[test]
    fn mrkdwn_reads_as_the_shell_writes() {
        let read = read_mrkdwn(
            "hey <@U1>, see <#C1> and <#C9|random>; <!here> <!subteam^S7|@eng> &amp; 1 &lt; 2 &gt; 0 :smile: :partyparrot: \
             :+1::skin-tone-3: at 10:30:45 <https://x.io/a?b=1&amp;c=2|the doc> <https://y.io> <mailto:a@b.co|a@b.co> \
             <!date^1392734382^{date}|Feb 18> *bold* _it_ ~gone~ `<@U1> :smile:`",
            &Known,
        );
        assert_eq!(
            read.text,
            "hey @Alice, see #general and #random; @here @eng & 1 < 2 > 0 😄 :partyparrot: 👍🏼 at 10:30:45 the doc \
             https://y.io a@b.co Feb 18 *bold* _it_ ~gone~ `@Alice :smile:`"
        );
        assert_eq!(
            read.mentions,
            ["Alice", "general", "random", "here", "eng", "Alice"]
        );
        assert_eq!(read.mention_ids, ["U1", "C1", "C9", "!here", "S7", "U1"]);
        assert_eq!(
            read.links,
            [("the doc".to_string(), "https://x.io/a?b=1&c=2".to_string())]
        );
        assert_eq!(read.emoji, ["partyparrot"]);
        // someone not known yet reads as their id, or the name Slack wrote beside it
        assert_eq!(read_mrkdwn("<@U9> <@U8|bo>", &Known).text, "@U9 @bo");
    }

    #[test]
    fn rich_text_reads_as_the_shell_writes() {
        let message = json!({
            "text": "fallback <!subteam^S7|@eng>",
            "blocks": [{"type": "rich_text", "elements": [
                {"type": "rich_text_section", "elements": [
                    {"type": "text", "text": "Hi "},
                    {"type": "user", "user_id": "U2"},
                    {"type": "text", "text": " look ", "style": {"bold": true}},
                    {"type": "link", "url": "https://x.io", "text": "here"},
                    {"type": "text", "text": " "},
                    {"type": "usergroup", "usergroup_id": "S7"},
                    {"type": "text", "text": " "},
                    {"type": "broadcast", "range": "channel"},
                    {"type": "emoji", "name": "wave", "skin_tone": 2},
                    {"type": "emoji", "name": "partyparrot"},
                    {"type": "channel", "channel_id": "C1"},
                    {"type": "text", "text": "\n"}
                ]},
                {"type": "rich_text_list", "style": "bullet", "elements": [
                    {"type": "rich_text_section", "elements": [{"type": "text", "text": "one", "style": {"italic": true, "strike": true}}]},
                    {"type": "rich_text_section", "elements": [{"type": "text", "text": "two", "style": {"code": true}}]}
                ]},
                {"type": "rich_text_list", "style": "ordered", "indent": 1, "elements": [
                    {"type": "rich_text_section", "elements": [{"type": "text", "text": "first"}]}
                ]},
                {"type": "rich_text_preformatted", "elements": [{"type": "text", "text": "let x = *1*;"}]},
                {"type": "rich_text_quote", "elements": [{"type": "text", "text": "said\nthis"}]}
            ]}]
        });
        let read = read_message(&message, &Known);
        assert_eq!(
            read.text,
            "Hi @Frank Brown *look* here @eng @channel👋🏻:partyparrot:#general\n- _~one~_\n- `two`\n  1. first\n```\nlet x = *1*;\n```\n> said\n> this"
        );
        assert_eq!(read.mention_ids, ["U2", "S7", "!channel", "C1"]);
        assert_eq!(read.mentions, ["Frank Brown", "eng", "channel", "general"]);
        assert_eq!(
            read.links,
            [("here".to_string(), "https://x.io".to_string())]
        );
        assert_eq!(read.emoji, ["partyparrot"]);
        // only layout blocks: the text is read instead
        let app = json!({"text": "Deploy *done*", "blocks": [{"type": "section", "text": {"type": "mrkdwn", "text": "x"}}]});
        assert_eq!(read_message(&app, &Known).text, "Deploy *done*");
    }

    #[test]
    fn what_is_sent_is_mrkdwn() {
        assert_eq!(
            write(
                "hi @U0123ABC & @!here, @channel and @S07ENG in #C1 #general #nope <3",
                &Known
            ),
            "hi <@U0123ABC> &amp; <!here>, <!channel> and <!subteam^S07ENG> in <#C1> <#C1|general> #nope &lt;3"
        );
        // as words only, never inside code, never mid-word
        assert_eq!(
            write("`@U0123ABC` a@U0123ABC.com email#C1", &Known),
            "`@U0123ABC` a@U0123ABC.com email#C1"
        );
        assert_eq!(write("```\n@here\n```", &Known), "```\n@here\n```");
        assert_eq!(
            write("*bold* _it_ ~gone~ @Alice. #C3PO", &Known),
            "*bold* _it_ ~gone~ @Alice. #C3PO"
        );
        assert_eq!(write("ping @U0123ABC.", &Known), "ping <@U0123ABC>.");
    }
}
