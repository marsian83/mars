//! A mail as the daemon keeps it: read out of its RFC 5322 form once, the body as text in
//! the store's message, the rest (whom it went to, its HTML cleaned for the shell, its
//! attachments, what it answers) as the message's raw JSON.

use std::collections::HashSet;
use std::sync::LazyLock;

use mail_parser::{Address, HeaderValue, MessageParser, MimeHeaders};
use serde::{Deserialize, Serialize};

use super::{layout, quote};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub address: String,
}

impl Person {
    /// "Alice Smith <alice@example.com>", or the address alone.
    pub fn line(&self) -> String {
        if self.name.is_empty() {
            return self.address.clone();
        }
        let plain = self
            .name
            .chars()
            .all(|c| c.is_alphanumeric() || " !#$%&'*+-/=?^_`{|}~".contains(c));
        if plain {
            format!("{} <{}>", self.name, self.address)
        } else {
            format!(
                "\"{}\" <{}>",
                self.name.replace('\\', "\\\\").replace('"', "\\\""),
                self.address
            )
        }
    }

    /// What to call them: their name, else their address.
    pub fn called(&self) -> &str {
        if self.name.is_empty() {
            &self.address
        } else {
            &self.name
        }
    }

    pub fn is(&self, address: &str) -> bool {
        self.address.eq_ignore_ascii_case(address)
    }
}

/// How mails are read now: a mail kept from an older reading (before the quote was cut
/// off, before layout tables were read as blocks) is read again.
pub const SHAPE: u32 = 2;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mail {
    pub id: String,
    /// Gmail's own id for it; 0 for an answer sent from here that Gmail hasn't filed yet.
    pub gmail_id: u64,
    pub subject: String,
    pub from: Person,
    pub reply_to: Vec<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    /// Whom it went to unseen (only your own mail, or a draft, says).
    pub bcc: Vec<Person>,
    pub ts: i64,
    /// The readable body above its quote (text/plain, else the HTML as text); kept in the
    /// store's text.
    #[serde(skip)]
    pub text: String,
    /// The HTML part above its quote, cleaned (`clean_html`); empty for a plain mail.
    pub html: String,
    /// The history it quotes, as text and as cleaned HTML; empty when nothing was cut off.
    pub quote: String,
    pub quote_html: String,
    /// (file name, type, bytes)
    pub attachments: Vec<(String, String, u64)>,
    /// What it answers, oldest first: an answer to it names these and it.
    pub references: Vec<String>,
    /// How it was read (SHAPE when read as mails are now).
    pub shape: u32,
    /// Brought in alone by a search or a folder: the rest of its thread wasn't looked at.
    pub shallow: bool,
    /// Only the start of it was fetched (a search brings in a mail's first PARTIAL bytes).
    pub partial: bool,
}

impl Mail {
    /// The body as written, its quote below its own words.
    pub fn whole_text(&self) -> String {
        if self.quote.is_empty() {
            self.text.clone()
        } else {
            format!("{}\n\n{}", self.text, self.quote)
        }
    }

    /// Kept from before mails were read as they are now, or only a part of it.
    pub fn stale(&self) -> bool {
        self.shape < SHAPE || self.partial
    }
}

/// A mail's id: its Message-ID, else Gmail's own id for it (an old mail sent without one).
pub fn id_of(message_id: Option<&str>, gmail_id: u64) -> String {
    match message_id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => id.to_string(),
        None => format!("{GMAIL_ID}{gmail_id}"),
    }
}

/// How an id made by `id_of` from Gmail's own id starts.
pub const GMAIL_ID: &str = "gmail-";

/// The id a mail's header gives it (the header fetched alone).
pub fn id_in_header(header: &[u8], gmail_id: u64) -> String {
    id_of(
        MessageParser::default()
            .parse_headers(header)
            .as_ref()
            .and_then(|m| m.message_id()),
        gmail_id,
    )
}

pub fn people(address: Option<&Address>) -> Vec<Person> {
    address.map_or_else(Vec::new, |address| {
        address
            .iter()
            .filter_map(|addr| {
                Some(Person {
                    name: addr.name().map(str::trim).unwrap_or_default().to_string(),
                    address: addr.address()?.trim().to_string(),
                })
            })
            .collect()
    })
}

fn texts(value: &HeaderValue) -> Vec<String> {
    match value {
        HeaderValue::Text(one) => vec![one.to_string()],
        HeaderValue::TextList(many) => many.iter().map(ToString::to_string).collect(),
        _ => Vec::new(),
    }
}

/// Reads a whole mail; `gmail_id` and `arrived` stand in for a missing Message-ID and Date.
pub fn read(raw: &[u8], gmail_id: u64, arrived: i64) -> Option<Mail> {
    let message = MessageParser::default().parse(raw)?;
    let id = id_of(message.message_id(), gmail_id);
    let html = message
        .html_part(0)
        .filter(|part| part.is_text_html())
        .and_then(|part| part.text_contents());
    let plain = message
        .text_part(0)
        .is_some_and(|part| !part.is_text_html());
    let text = message
        .body_text(0)
        .map(|text| text.trim_end().to_string())
        .unwrap_or_default();
    let body = quote::split(html, &text, plain);
    let mut references = texts(message.references());
    for answered in texts(message.in_reply_to()) {
        if !references.contains(&answered) {
            references.push(answered);
        }
    }
    let attachments = message
        .attachments()
        .map(|part| {
            let mime = part
                .content_type()
                .map_or_else(String::new, |kind| match kind.subtype() {
                    Some(sub) => format!("{}/{sub}", kind.ctype()),
                    None => kind.ctype().to_string(),
                });
            (
                part.attachment_name().unwrap_or("attachment").to_string(),
                mime,
                part.contents().len() as u64,
            )
        })
        .collect();
    Some(Mail {
        subject: message.subject().unwrap_or_default().trim().to_string(),
        from: people(message.from())
            .into_iter()
            .next()
            .unwrap_or_default(),
        reply_to: people(message.reply_to()),
        to: people(message.to()),
        cc: people(message.cc()),
        bcc: people(message.bcc()),
        ts: message
            .date()
            .map_or(arrived, mail_parser::DateTime::to_timestamp),
        text: body.text,
        html: body.html,
        quote: body.quote,
        quote_html: body.quote_html,
        attachments,
        references,
        id,
        gmail_id,
        shape: SHAPE,
        ..Mail::default()
    })
}

/// One attachment's bytes, read out of the whole mail again.
pub fn attachment(raw: &[u8], index: u32) -> Option<Vec<u8>> {
    let message = MessageParser::default().parse(raw)?;
    Some(
        message
            .attachments()
            .nth(index as usize)?
            .contents()
            .to_vec(),
    )
}

/// The mail as its sender wrote it, as a page: its HTML untouched but for scripts (which
/// a page from a mail never runs), or its text kept as it is.
pub fn original(raw: &[u8]) -> Option<String> {
    let message = MessageParser::default().parse(raw)?;
    let guard = "<meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'\">";
    if let Some(html) = message
        .html_part(0)
        .filter(|part| part.is_text_html())
        .and_then(|part| part.text_contents())
    {
        return Some(format!("{guard}{html}"));
    }
    let text = message.body_text(0).unwrap_or_default();
    Some(format!(
        "{guard}<pre style=\"white-space: pre-wrap\">{}</pre>",
        crate::notify::escape(&text)
    ))
}

/// What Qt's rich text draws of HTML, and nothing that reaches out: no images, no styles
/// (but whether something is hidden, for `layout`), no scripts, links only to the web and
/// to mail.
static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut cleaner = ammonia::Builder::empty();
    cleaner
        .tags(HashSet::from([
            "p",
            "br",
            "div",
            "span",
            "b",
            "strong",
            "i",
            "em",
            "u",
            "s",
            "a",
            "ul",
            "ol",
            "li",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "blockquote",
            "pre",
            "code",
            "table",
            "thead",
            "tbody",
            "tr",
            "td",
            "th",
            "hr",
        ]))
        .clean_content_tags(HashSet::from(["script", "style", "title"]))
        .url_schemes(HashSet::from(["http", "https", "mailto"]))
        .add_generic_attributes(["style"])
        .filter_style_properties(HashSet::from(["display"]))
        .link_rel(None);
    cleaner
});

pub fn clean_html(html: &str) -> String {
    layout::untable(&CLEANER.clean(html).to_string())
}

/// A thread's name: its subject without the answers' marks, "(no subject)" for none.
pub fn thread_name(subject: &str) -> &str {
    match topic(subject) {
        "" => "(no subject)",
        topic => topic,
    }
}

/// A subject as a thread is named: without the "Re:" and "Fwd:" answers put before it.
pub fn topic(subject: &str) -> &str {
    let mut rest = subject.trim();
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(prefix) = ["re:", "fwd:", "fw:", "aw:", "wg:"]
            .iter()
            .find(|prefix| lower.starts_with(*prefix))
        else {
            return rest;
        };
        rest = rest[prefix.len()..].trim_start();
    }
}

#[cfg(test)]
mod tests {
    use super::{GMAIL_ID, Person, clean_html, id_in_header, read, topic};

    const MAIL: &str = "Message-ID: <a1@example.com>\r\n\
From: Alice Smith <alice@example.com>\r\n\
To: You <you@example.com>, Frank <frank@example.com>\r\n\
Cc: olivia@example.com\r\n\
Subject: Re: Lunch on Friday\r\n\
Date: Tue, 17 Nov 2026 10:00:00 +0000\r\n\
In-Reply-To: <a0@example.com>\r\n\
References: <z9@example.com> <a0@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: multipart/alternative; boundary=\"c\"\r\n\
\r\n\
--c\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Friday works. See https://example.com/menu\r\n\
--c\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<html><head><style>p{color:red}</style><title>t</title></head><body><p onclick=\"x()\">Friday <b>works</b>.</p>\
<img src=\"https://tracker.example.com/p.gif\"><a href=\"javascript:x()\">x</a><a href=\"https://example.com/menu\">menu</a>\
<script>x()</script></body></html>\r\n\
--c--\r\n\
--b\r\n\
Content-Type: application/pdf\r\n\
Content-Disposition: attachment; filename=\"menu.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQK\r\n\
--b--\r\n";

    #[test]
    fn a_mail_reads_into_what_the_shell_shows() {
        let mail = read(MAIL.as_bytes(), 7, 0).unwrap();
        assert_eq!(mail.id, "a1@example.com");
        assert_eq!(
            mail.from,
            Person {
                name: "Alice Smith".into(),
                address: "alice@example.com".into()
            }
        );
        assert_eq!(
            mail.to.iter().map(Person::line).collect::<Vec<_>>(),
            ["You <you@example.com>", "Frank <frank@example.com>"]
        );
        assert_eq!(mail.cc[0].line(), "olivia@example.com");
        assert_eq!(mail.ts, 1_794_909_600);
        assert_eq!(mail.text, "Friday works. See https://example.com/menu");
        assert_eq!(mail.references, ["z9@example.com", "a0@example.com"]);
        assert_eq!(
            mail.attachments,
            [("menu.pdf".to_string(), "application/pdf".to_string(), 9)]
        );
    }

    #[test]
    fn html_keeps_only_what_draws_and_nothing_that_reaches_out() {
        let mail = read(MAIL.as_bytes(), 7, 0).unwrap();
        assert_eq!(
            mail.html,
            "<p>Friday <b>works</b>.</p><a>x</a><a href=\"https://example.com/menu\">menu</a>"
        );
        assert_eq!(
            clean_html("<table><tr><td colspan=\"2\">a</td><td>b</td></tr></table>"),
            "<table><tbody><tr><td colspan=\"2\">a</td><td>b</td></tr></tbody></table>"
        );
        assert_eq!(
            clean_html(
                "<div style=\"color: red; display:none\">preview</div><p style=\"color:red\">hi</p>"
            ),
            "<p>hi</p>"
        );
    }

    #[test]
    fn a_mail_without_a_message_id_takes_gmail_s() {
        assert_eq!(
            id_in_header(b"Subject: hi\r\n\r\n", 42),
            format!("{GMAIL_ID}42")
        );
        assert_eq!(id_in_header(b"Message-ID: <x@y>\r\n\r\n", 42), "x@y");
    }

    #[test]
    fn a_thread_is_named_without_its_answers_marks() {
        assert_eq!(topic("Re: Fwd: RE: Lunch"), "Lunch");
        assert_eq!(topic("Return of the menu"), "Return of the menu");
    }
}
