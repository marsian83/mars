use crate::util::py;

const MOST_EMOJI: usize = 12;

pub(crate) fn big(text: &str) -> bool {
    let stripped = py::strip(text);
    let count = stripped.chars().count();
    (1..=MOST_EMOJI).contains(&count) && stripped.chars().all(emoji_only)
}

fn emoji_only(c: char) -> bool {
    matches!(c,
        '\u{1f000}'..='\u{1faff}'
        | '\u{2600}'..='\u{27bf}'
        | '\u{2b00}'..='\u{2bff}'
        | '\u{200d}'
        | '\u{fe0f}'
        | '\u{e0020}'..='\u{e007f}')
}

fn text_style(c: char) -> bool {
    matches!(c,
        '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
        | '\u{2194}'..='\u{2199}' | '\u{21a9}' | '\u{21aa}' | '\u{2300}'..='\u{23ff}'
        | '\u{24c2}' | '\u{25aa}'..='\u{25fe}' | '\u{2600}'..='\u{27bf}' | '\u{2934}'
        | '\u{2935}' | '\u{2b05}'..='\u{2b55}' | '\u{3030}' | '\u{303d}' | '\u{3297}'
        | '\u{3299}')
}

fn asks_how_drawn(c: char) -> bool {
    matches!(c, '\u{fe0e}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

pub(crate) fn emoji_style(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if text_style(c) && !chars.peek().is_some_and(|&next| asks_how_drawn(next)) {
            out.push('\u{fe0f}');
        }
    }
    out
}
