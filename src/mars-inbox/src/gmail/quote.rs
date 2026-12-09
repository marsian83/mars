//! Where a mail's own words end and the history it quotes begins, so the history can fold
//! away under them. Read off the mail as its program wrote it: an HTML mail by the marks
//! each program leaves on the quote (Gmail's `gmail_quote`, a `blockquote type="cite"`,
//! Outlook's header block), a plain one by its "On … wrote:" line and the `>` lines after.
//!
//! Nothing is cut where the cut would leave nothing above it, or where the answer is written
//! between pieces of the quote (or under it): all of that is the mail's own.

use mail_parser::decoders::html::html_to_text;

use super::mail::clean_html;

/// A mail's body, cut where its quote starts.
#[derive(Debug, Default, PartialEq)]
pub struct Body {
    /// Its own words, as text, and as cleaned HTML ("" for a plain mail).
    pub text: String,
    pub html: String,
    /// What it quotes, as text, and as cleaned HTML ("" for a plain mail): "" when nothing is cut.
    pub quote: String,
    pub quote_html: String,
}

/// Cuts a mail's body: its HTML part (if it has one, as sent), its text (the text/plain
/// part when `plain`, else the HTML as text). A mail with HTML is cut where its HTML is,
/// so the two halves always show the same thing; a plain one by its text.
pub fn split(html: Option<&str>, text: &str, plain: bool) -> Body {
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

/// One tag as found in HTML: where it starts and ends, its name (lowercase), whether it
/// closes, and its attributes as written.
#[derive(Debug)]
struct Tag<'a> {
    start: usize,
    end: usize,
    name: String,
    closing: bool,
    attributes: &'a str,
}

impl Tag<'_> {
    /// An attribute's value (any case of its name), entities left as written.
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
                let (found, left) = match after.chars().next() {
                    Some(quote @ ('"' | '\'')) => {
                        let inner = &after[1..];
                        let end = inner.find(quote).unwrap_or(inner.len());
                        (&inner[..end], inner.get(end + 1..).unwrap_or(""))
                    }
                    _ => {
                        let end = after.find(char::is_whitespace).unwrap_or(after.len());
                        (&after[..end], &after[end..])
                    }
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

/// The tags of an HTML document in order, comments and what's inside style and script
/// left out.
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

/// Where a tag whose attributes start at `from` ends (just past its `>`), quotes respected.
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

/// What a tag starting a quote is: a quote of its own (whatever follows it is the mail's
/// again), or a header (what follows it to the end is the quoted mail).
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Quote,
    Header,
}

/// Outlook (web, desktop, Mac): the block that starts the quoted mail.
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
            600,
        ))
    {
        return Some(Mark::Header);
    }
    if tag.name == "hr" && header_follows(&text_from(html, tag.end, 600)) {
        return Some(Mark::Header);
    }
    None
}

/// The text of HTML from `from` on, tags left out, at most `chars` of it.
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

/// A quoted mail's header starts here: "From: … Sent: … To: …" (in a few languages), or
/// "-----Original Message-----".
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

/// Where the element opened by `tags[open]` ends (just past its closing tag), else the end.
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

/// The byte where the HTML's quote starts, where there is one to fold.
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

/// HTML that shows some words (not only space, line breaks and empty blocks).
fn has_words(html: &str) -> bool {
    !html_to_text(html).trim().is_empty()
}

/// The words before a reply's quote, in the languages mail is mostly written in: "On … wrote:",
/// "Am … schrieb …:", "Le … a écrit :", "El … escribió:", "Il … ha scritto:", "Op … schreef …:".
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

/// A forwarded mail starts here.
fn forwards(line: &str) -> bool {
    let line = line.trim();
    (line.starts_with("-----") && line.contains("Forwarded message"))
        || line == "Begin forwarded message:"
}

/// The byte where a plain mail's quote starts, where there is one to fold.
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

/// "From: …" followed within a few lines by "Sent:" or "Date:", and "To:" or "Subject:".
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
mod tests {
    use super::{Body, html_cut, split, text_cut};

    fn cut_html(html: &str) -> Option<(&str, &str)> {
        html_cut(html).map(|at| html.split_at(at))
    }

    #[test]
    fn gmail_s_quote_folds_under_the_answer() {
        let html = r#"<div dir="ltr">Friday works.<div><br></div><div>Frank</div></div><br><div class="gmail_quote gmail_quote_container"><div dir="ltr" class="gmail_attr">On Tue, 17 Nov 2026 at 10:00, Alice Smith &lt;<a href="mailto:alice@example.com">alice@example.com</a>&gt; wrote:<br></div><blockquote class="gmail_quote" style="margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex"><div dir="ltr">Lunch on Friday?</div></blockquote></div>"#;
        let text = "Friday works.\r\n\r\nFrank\r\n\r\nOn Tue, 17 Nov 2026 at 10:00, Alice Smith <alice@example.com>\r\nwrote:\r\n\r\n> Lunch on Friday?\r\n>\r\n";
        let body = split(Some(html), text, true);
        assert_eq!(body.text, "Friday works.\r\n\r\nFrank");
        assert!(body.quote.starts_with("On Tue, 17 Nov 2026"));
        assert!(body.quote.ends_with("> Lunch on Friday?\r\n>"));
        assert_eq!(
            body.html,
            r#"<div>Friday works.<div><br></div><div>Frank</div></div><br>"#
        );
        assert!(body.quote_html.starts_with("<div><div>On Tue, 17 Nov 2026"));
        assert!(
            body.quote_html
                .contains("<blockquote><div>Lunch on Friday?</div></blockquote>")
        );
    }

    #[test]
    fn apple_mail_s_cited_blockquote_folds() {
        let html = r#"<html><head><meta http-equiv="content-type" content="text/html; charset=utf-8"></head><body dir="auto"><div dir="ltr">Sounds good, see you then.</div><div dir="ltr"><br><blockquote type="cite">On 17 Nov 2026, at 10:00, Alice Smith &lt;alice@example.com&gt; wrote:<br><br></blockquote></div><blockquote type="cite"><div dir="ltr">Lunch on Friday?</div></blockquote></body></html>"#;
        let (above, below) = cut_html(html).unwrap();
        assert!(above.ends_with("<div dir=\"ltr\"><br>"));
        assert!(below.starts_with("<blockquote type=\"cite\">On 17 Nov"));
        let body = split(Some(html), "Sounds good, see you then.", false);
        assert_eq!(body.text, "Sounds good, see you then.");
        assert!(body.quote.contains("Lunch on Friday?"));
    }

    #[test]
    fn thunderbird_s_cite_prefix_starts_the_quote() {
        let html = r#"<p>Done, thanks.</p><div class="moz-cite-prefix">On 17/11/2026 10:00, Alice wrote:<br></div><blockquote type="cite" cite="mid:a1@example.com">Can you send the file?</blockquote>"#;
        let (above, below) = cut_html(html).unwrap();
        assert_eq!(above, "<p>Done, thanks.</p>");
        assert!(below.starts_with("<div class=\"moz-cite-prefix\">"));
    }

    #[test]
    fn outlook_s_reply_header_starts_the_quote() {
        let web = r#"<div style="font-family:Aptos"><p>Approved.</p></div><div id="appendonsend"></div><hr style="display:inline-block;width:98%" tabindex="-1"><div id="divRplyFwdMsg" dir="ltr"><font face="Calibri"><b>From:</b> Alice Smith<br><b>Sent:</b> Tuesday, November 17, 2026 10:00<br><b>To:</b> Frank<br><b>Subject:</b> Budget</font></div><div>Can you approve the budget?</div>"#;
        let (above, below) = cut_html(web).unwrap();
        assert!(above.ends_with("<p>Approved.</p></div>"));
        assert!(below.starts_with("<div id=\"appendonsend\">"));
        assert!(below.ends_with("Can you approve the budget?</div>"));
        let desktop = r#"<div class="WordSection1"><p class="MsoNormal">Approved.<o:p></o:p></p><p class="MsoNormal"><o:p>&nbsp;</o:p></p><div><div style="border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0in 0in 0in"><p class="MsoNormal"><b>From:</b> Alice Smith &lt;alice@example.com&gt; <br><b>Sent:</b> Tuesday, November 17, 2026 10:00 AM<br><b>To:</b> Frank &lt;frank@example.com&gt;<br><b>Subject:</b> Budget<o:p></o:p></p></div></div><p class="MsoNormal">Can you approve the budget?<o:p></o:p></p></div>"#;
        let (above, below) = cut_html(desktop).unwrap();
        assert!(above.ends_with("&nbsp;</o:p></p>"));
        assert!(below.starts_with("<div><div style=\"border:none;border-top"));
    }

    #[test]
    fn a_plain_answer_folds_from_its_on_wrote_line() {
        let text = "Friday works.\n\nOn Tue, 17 Nov 2026 at 10:00, Alice Smith <alice@example.com> wrote:\n> Lunch on Friday?\n> Or Monday.\n";
        let at = text_cut(text).unwrap();
        assert_eq!(&text[at..at + 7], "On Tue,");
        let body = split(None, text, true);
        assert_eq!(body, Body {
            text: "Friday works.".into(),
            quote: "On Tue, 17 Nov 2026 at 10:00, Alice Smith <alice@example.com> wrote:\n> Lunch on Friday?\n> Or Monday.".into(),
            ..Body::default()
        });
        let signed = "Yes.\n\nOn Mon, Alice wrote:\n\n> Coming?\n\n-- \nFrank\n";
        assert_eq!(&signed[..text_cut(signed).unwrap()], "Yes.\n\n");
        let german = "Ja.\n\nAm 17.11.2026 um 10:00 schrieb Alice Smith <alice@example.com>:\n> Kommst du?\n";
        assert!(text_cut(german).is_some());
    }

    #[test]
    fn outlook_and_forwarded_plain_mail_fold_from_their_header() {
        let text = "Approved.\r\n\r\n________________________________\r\nFrom: Alice Smith <alice@example.com>\r\nSent: Tuesday, November 17, 2026 10:00\r\nTo: Frank\r\nSubject: Budget\r\n\r\nCan you approve it?\r\n";
        let at = text_cut(text).unwrap();
        assert!(text[at..].starts_with("_____"));
        let old =
            "Fine.\n\n-----Original Message-----\nFrom: Alice\nSent: Monday\nTo: Frank\n\nHi\n";
        assert!(text[..text_cut(text).unwrap()].ends_with("Approved.\r\n\r\n"));
        assert!(old[text_cut(old).unwrap()..].starts_with("-----Original"));
        let forwarded = "See below.\n\n---------- Forwarded message ---------\nFrom: Alice <alice@example.com>\nDate: Tue, 17 Nov 2026\nSubject: Menu\n\nThe menu.\n";
        assert!(forwarded[text_cut(forwarded).unwrap()..].starts_with("----------"));
    }

    #[test]
    fn nothing_is_cut_that_would_hide_the_answer() {
        let only_quote = "On Tue, Alice wrote:\n> Lunch?\n";
        assert_eq!(text_cut(only_quote), None);
        let below = "Hi,\n\nOn Tue, Alice wrote:\n> Lunch?\n\nYes, Friday.\n";
        assert_eq!(text_cut(below), None);
        let interleaved = "On Tue, Alice wrote:\n> Lunch?\nYes.\n> Friday?\nNo, Monday.\n";
        assert_eq!(text_cut(interleaved), None);
        let forwarded_alone = r#"<div dir="ltr"><br><br><div class="gmail_quote"><div class="gmail_attr">---------- Forwarded message ---------<br>From: Alice</div><div>The menu.</div></div></div>"#;
        assert_eq!(html_cut(forwarded_alone), None);
        let between = r#"<div>See inline.</div><blockquote type="cite">Lunch?</blockquote><div>Yes.</div><blockquote type="cite">Friday?</blockquote><div>No.</div>"#;
        assert_eq!(html_cut(between), None);
        let plain_html = "<p>Meeting moved to 3pm. From: the office. Sent: by the bot.</p>";
        assert_eq!(html_cut(plain_html), None);
        let mentions = r#"<style>.gmail_quote{color:grey}</style><!-- <div class="gmail_quote"> --><p>Nothing quoted here.</p>"#;
        assert_eq!(html_cut(mentions), None);
        let body = split(
            Some("<p>Hello</p>"),
            "Hello\n\nOn Tue, Alice wrote:\n> hi\n",
            true,
        );
        assert_eq!(
            (body.text.as_str(), body.quote.as_str()),
            ("Hello\n\nOn Tue, Alice wrote:\n> hi\n", "")
        );
    }

    #[test]
    fn a_plain_part_that_doesn_t_cut_follows_the_html() {
        let html = r#"<div>Sure.</div><div class="gmail_quote">On Tue, Alice wrote:<blockquote class="gmail_quote">Lunch?</blockquote></div>"#;
        let body = split(Some(html), "Sure.\n\nOn Tue, Alice wrote:\nLunch?", true);
        assert_eq!(body.text, "Sure.");
        assert!(body.quote.contains("Lunch?"));
        assert_eq!(body.html, "<div>Sure.</div>");
    }
}
