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

mod html;
mod tags;
mod text;

use html::html_cut;
use text::text_cut;

#[cfg(test)]
mod tests;
