use mail_parser::decoders::html::html_to_text;

use super::mail::clean_html;

#[derive(Debug, Default, PartialEq)]
pub(super) struct Body {
    pub text: String,
    pub html: String,
    pub quote: String,
    pub quote_html: String,
}

pub(super) fn split(html: Option<&str>, text: &str, plain: bool) -> Body {
    let whole = |text: &str, html: &str| Body {
        text: text.to_string(),
        html: html.to_string(),
        ..Body::default()
    };
    let Some(html) = html else {
        return match text_cut(text) {
            Some(at) => Body {
                text: text[..at].trim_end().to_string(),
                quote: text[at..].trim_end().to_string(),
                ..Body::default()
            },
            None => whole(text, ""),
        };
    };
    let Some(at) = html_cut(html) else {
        return whole(text, &clean_html(html));
    };
    let (above, below) = html.split_at(at);
    let (text, quote) = match text_cut(text).filter(|_| plain) {
        Some(cut) => (
            text[..cut].trim_end().to_string(),
            text[cut..].trim_end().to_string(),
        ),
        None => (
            html_to_text(above).trim().to_string(),
            html_to_text(below).trim().to_string(),
        ),
    };
    Body {
        text,
        html: clean_html(above),
        quote,
        quote_html: clean_html(below),
    }
}

#[derive(Debug)]
struct Tag<'a> {
    start: usize,
    end: usize,
    name: String,
    closing: bool,
    attributes: &'a str,
}

impl Tag<'_> {
    fn attribute(&self, wanted: &str) -> Option<&str> {
        let mut rest = self.attributes;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if rest.is_empty() {
                return None;
            }
            let name_end = rest
                .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
                .unwrap_or(rest.len());
            let name = &rest[..name_end];
            rest = rest[name_end..].trim_start();
            let mut value = "";
            if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_start();
                let (found, left) = if let Some(quote @ ('"' | '\'')) = after.chars().next() {
                    let inner = &after[1..];
                    let end = inner.find(quote).unwrap_or(inner.len());
                    (&inner[..end], inner.get(end + 1..).unwrap_or(""))
                } else {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    (&after[..end], &after[end..])
                };
                value = found;
                rest = left;
            }
            if name.eq_ignore_ascii_case(wanted) {
                return Some(value);
            }
        }
    }

    fn has_class(&self, class: &str) -> bool {
        self.attribute("class")
            .is_some_and(|classes| classes.split_whitespace().any(|one| one == class))
    }
}

fn tags(html: &str) -> Vec<Tag<'_>> {
    let mut found = Vec::new();
    let bytes = html.as_bytes();
    let mut at = 0;
    while let Some(offset) = html[at..].find('<') {
        let start = at + offset;
        let rest = &html[start..];
        if rest.starts_with("<!--") {
            at = rest.find("-->").map_or(html.len(), |end| start + end + 3);
            continue;
        }
        let closing = rest.starts_with("</");
        let name_start = start + if closing { 2 } else { 1 };
        let name_len = html[name_start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == ':'))
            .unwrap_or(0);
        if name_len == 0 || !bytes[name_start].is_ascii_alphabetic() {
            at = rest.find('>').map_or(html.len(), |end| start + end + 1);
            if !closing && !rest.starts_with("<!") && !rest.starts_with("<?") {
                at = start + 1;
            }
            continue;
        }
        let name = html[name_start..name_start + name_len].to_ascii_lowercase();
        let attributes_start = name_start + name_len;
        let end = tag_end(html, attributes_start);
        let attributes = &html[attributes_start..end.saturating_sub(1).max(attributes_start)];
        at = end;
        if !closing
            && matches!(
                name.as_str(),
                "style" | "script" | "title" | "textarea" | "xmp"
            )
        {
            let lower = html[end..].to_ascii_lowercase();
            at = lower
                .find(&format!("</{name}"))
                .map_or(html.len(), |close| end + close);
        }
        found.push(Tag {
            start,
            end,
            name,
            closing,
            attributes,
        });
    }
    found
}

fn tag_end(html: &str, from: usize) -> usize {
    let mut quote = None;
    for (offset, c) in html[from..].char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if c == open => quote = None,
            (None, '>') => return from + offset + 1,
            _ => {}
        }
    }
    html.len()
}

const HEADER_WINDOW: usize = 600;

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Quote,
    Header,
}

const OUTLOOK_IDS: [&str; 7] = [
    "divrplyfwdmsg",
    "x_divrplyfwdmsg",
    "appendonsend",
    "x_appendonsend",
    "mail-editor-reference-message-container",
    "x_mail-editor-reference-message-container",
    "olk_src_body_section",
];

fn mark(tags: &[Tag], index: usize, html: &str) -> Option<Mark> {
    let tag = &tags[index];
    if tag.closing {
        return None;
    }
    let quoting_class = [
        "gmail_quote",
        "gmail_quote_container",
        "moz-cite-prefix",
        "yahoo_quoted",
        "protonmail_quote",
    ];
    if quoting_class.iter().any(|class| tag.has_class(class)) {
        return Some(Mark::Quote);
    }
    if tag.name == "blockquote"
        && tag
            .attribute("type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("cite"))
    {
        return Some(Mark::Quote);
    }
    if tag
        .attribute("id")
        .is_some_and(|id| OUTLOOK_IDS.contains(&id.to_ascii_lowercase().as_str()))
        || tag.has_class("OutlookMessageHeader")
    {
        return Some(Mark::Header);
    }
    if matches!(tag.name.as_str(), "div" | "p")
        && header_follows(&text_from(
            &html[..element_end(tags, index, html)],
            tag.end,
            HEADER_WINDOW,
        ))
    {
        return Some(Mark::Header);
    }
    if tag.name == "hr" && header_follows(&text_from(html, tag.end, HEADER_WINDOW)) {
        return Some(Mark::Header);
    }
    None
}

fn text_from(html: &str, from: usize, chars: usize) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in html[from..].chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                text.push(' ');
            }
            _ if !in_tag => text.push(c),
            _ => {}
        }
        if text.len() >= chars * 2 {
            break;
        }
    }
    let text = text.replace("&nbsp;", " ");
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(chars)
        .collect()
}

fn header_follows(text: &str) -> bool {
    if text.starts_with("-----Original Message-----")
        || text.starts_with("----- Original Message -----")
    {
        return true;
    }
    let froms = ["From:", "De :", "De:", "Von:", "Van:", "Da:"];
    let dates = [
        "Sent:",
        "Date:",
        "Envoyé :",
        "Gesendet:",
        "Verzonden:",
        "Inviato:",
        "Enviado:",
        "Fecha:",
    ];
    let rest = [
        "To:",
        "Subject:",
        "À :",
        "An:",
        "Aan:",
        "A:",
        "Para:",
        "Betreff:",
        "Objet :",
        "Onderwerp:",
        "Oggetto:",
        "Asunto:",
    ];
    froms.iter().any(|from| text.starts_with(from))
        && dates.iter().any(|date| text.contains(date))
        && rest.iter().any(|field| text.contains(field))
}

fn element_end(tags: &[Tag], open: usize, html: &str) -> usize {
    let name = &tags[open].name;
    let mut depth = 0;
    for tag in &tags[open..] {
        if &tag.name != name {
            continue;
        }
        if tag.closing {
            depth -= 1;
            if depth == 0 {
                return tag.end;
            }
        } else {
            depth += 1;
        }
    }
    html.len()
}

fn html_cut(html: &str) -> Option<usize> {
    let tags = tags(html);
    let mut regions: Vec<(usize, usize)> = Vec::new();
    let mut header = false;
    for (index, tag) in tags.iter().enumerate() {
        if regions.last().is_some_and(|(_, end)| tag.start < *end) {
            continue;
        }
        match mark(&tags, index, html) {
            Some(Mark::Header) => {
                regions.push((tag.start, html.len()));
                header = true;
                break;
            }
            Some(Mark::Quote) => regions.push((tag.start, element_end(&tags, index, html))),
            None => {}
        }
    }
    let (start, _) = *regions.first()?;
    if !header {
        let between = regions
            .windows(2)
            .any(|pair| has_words(&html[pair[0].1..pair[1].0]));
        if between {
            return None;
        }
    }
    has_words(&html[..start]).then_some(start)
}

fn has_words(html: &str) -> bool {
    !html_to_text(html).trim().is_empty()
}

fn introduces_quote(line: &str) -> bool {
    let line = line.trim();
    let says = |start: &str, ends: &[&str]| {
        line.starts_with(start) && ends.iter().any(|end| line.ends_with(end))
    };
    says("On ", &["wrote:"])
        || says("Am ", &["schrieb:"])
        || (line.starts_with("Am ") && line.contains(" schrieb ") && line.ends_with(':'))
        || says("Le ", &["a écrit :", "a écrit:"])
        || says("El ", &["escribió:"])
        || says("Il ", &["ha scritto:"])
        || (line.starts_with("Op ") && line.contains(" schreef ") && line.ends_with(':'))
        || says("Em ", &["escreveu:"])
}

fn quoted(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

fn forwards(line: &str) -> bool {
    let line = line.trim();
    (line.starts_with("-----") && line.contains("Forwarded message"))
        || line == "Begin forwarded message:"
}

fn text_cut(text: &str) -> Option<usize> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        lines.push((at, line.trim_end_matches(['\r', '\n'])));
        at += line.len();
    }
    let blank = |line: &str| line.trim().is_empty();
    for (index, (start, line)) in lines.iter().enumerate() {
        let next = lines.get(index + 1).map_or("", |(_, next)| next);
        let joined = format!("{} {}", line.trim(), next.trim());
        let attribution = if introduces_quote(line) {
            Some(index + 1)
        } else if line.trim_start().starts_with("On ") && introduces_quote(&joined) {
            Some(index + 2)
        } else {
            None
        };
        if let Some(after) = attribution {
            let first_quoted = lines[after.min(lines.len())..]
                .iter()
                .position(|(_, line)| !blank(line));
            let Some(first) = first_quoted.map(|skip| after + skip) else {
                continue;
            };
            if !quoted(lines[first].1) {
                continue;
            }
            let run_end = lines[first..]
                .iter()
                .position(|(_, line)| !quoted(line) && !blank(line))
                .map_or(lines.len(), |n| first + n);
            let after_run = &lines[run_end..];
            let signature = after_run
                .first()
                .is_some_and(|(_, line)| line.trim_end() == "--" || *line == "-- ");
            if !after_run.is_empty() && !signature {
                return None;
            }
            return above_has_words(&lines, index).then_some(*start);
        }
        if line.trim_start().starts_with("-----") && line.contains("Original Message")
            || forwards(line)
        {
            return above_has_words(&lines, index).then_some(*start);
        }
        if line.starts_with("From:") && outlook_header(&lines[index..]) {
            let ruled = index.checked_sub(1).filter(|before| {
                let ruler = lines[*before].1.trim();
                ruler.len() >= 10 && ruler.chars().all(|c| c == '_' || c == '-')
            });
            let cut = ruled.unwrap_or(index);
            return above_has_words(&lines, cut).then_some(lines[cut].0);
        }
    }
    None
}

fn outlook_header(lines: &[(usize, &str)]) -> bool {
    let near: Vec<&str> = lines
        .iter()
        .take(6)
        .map(|(_, line)| line.trim_start())
        .collect();
    near.iter()
        .any(|line| line.starts_with("Sent:") || line.starts_with("Date:"))
        && near
            .iter()
            .any(|line| line.starts_with("To:") || line.starts_with("Subject:"))
}

fn above_has_words(lines: &[(usize, &str)], before: usize) -> bool {
    lines[..before]
        .iter()
        .any(|(_, line)| !line.trim().is_empty())
}

#[cfg(test)]
mod tests;
