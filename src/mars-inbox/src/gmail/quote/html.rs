use mail_parser::decoders::html::html_to_text;

use super::tags::{Tag, tags};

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

pub(super) fn html_cut(html: &str) -> Option<usize> {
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
