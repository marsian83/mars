use grammers_client::message::InputMessage;
use grammers_tl_types as tl;

pub(super) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Bold,
    Italic,
    Strike,
    Code,
    Pre,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok {
    C(char),
    Open(Style),
    Close(Style),
}

const STYLE_MARKS: [(char, Style); 3] = [
    ('*', Style::Bold),
    ('_', Style::Italic),
    ('~', Style::Strike),
];
const HTTPS: &str = "https://";
const HTTP: &str = "http://";

pub(in crate::telegram) fn input(text: &str) -> InputMessage {
    let (plain, entities) = parse(text);
    InputMessage::new().text(plain).fmt_entities(entities)
}

pub(in crate::telegram) fn parse(text: &str) -> (String, Vec<tl::enums::MessageEntity>) {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::with_capacity(chars.len());
    for (block, piece) in blocks(&chars) {
        if block {
            push_block(&mut toks, piece);
        } else {
            push_unblocked(&mut toks, piece);
        }
    }
    entities_of(&toks).unwrap_or_else(|| (text.to_string(), Vec::new()))
}

fn tokens(chars: &[char]) -> Vec<Tok> {
    chars.iter().map(|&c| Tok::C(c)).collect()
}

fn push_block(toks: &mut Vec<Tok>, piece: &[char]) {
    toks.push(Tok::Open(Style::Pre));
    toks.extend(tokens(piece));
    toks.push(Tok::Close(Style::Pre));
}

fn push_unblocked(toks: &mut Vec<Tok>, piece: &[char]) {
    for (link, part) in links(piece) {
        let part = tokens(part);
        if link {
            toks.extend(part);
        } else {
            push_with_code(toks, &part);
        }
    }
}

fn push_with_code(toks: &mut Vec<Tok>, part: &[Tok]) {
    let mut from = 0;
    let mut bits: Vec<(bool, &[Tok])> = Vec::new();
    for (open, close) in pairs(part, '`') {
        bits.push((false, &part[from..open]));
        bits.push((true, &part[open + 1..close]));
        from = close + 1;
    }
    bits.push((false, &part[from..]));
    for (code, bit) in bits {
        if code {
            toks.push(Tok::Open(Style::Code));
            toks.extend_from_slice(bit);
            toks.push(Tok::Close(Style::Code));
            continue;
        }
        let mut bit = bit.to_vec();
        for (m, style) in STYLE_MARKS {
            bit = mark(bit, m, style);
        }
        toks.extend(bit);
    }
}

fn is_space(tok: Option<&Tok>) -> bool {
    matches!(tok, Some(Tok::C(c)) if c.is_whitespace())
}

fn pairs(toks: &[Tok], mark: char) -> Vec<(usize, usize)> {
    let wordish = |tok: Option<&Tok>| matches!(tok, Some(Tok::C(c)) if is_word(*c) || *c == mark);
    let mut found = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let opens = toks[i] == Tok::C(mark)
            && !(i > 0 && wordish(toks.get(i - 1)))
            && toks.get(i + 1).is_some()
            && !is_space(toks.get(i + 1));
        if opens {
            let mut j = i + 1;
            while j < toks.len() && toks[j] != Tok::C(mark) && toks[j] != Tok::C('\n') {
                j += 1;
            }
            if j < toks.len()
                && toks[j] == Tok::C(mark)
                && j >= i + 2
                && !is_space(toks.get(j - 1))
                && !wordish(toks.get(j + 1))
            {
                found.push((i, j));
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    found
}

fn blocks(chars: &[char]) -> Vec<(bool, &[char])> {
    let fence = |i: usize| chars.get(i..i + 3) == Some(&['`', '`', '`'][..]);
    let mut out = Vec::new();
    let (mut from, mut i) = (0, 0);
    while i + 3 <= chars.len() {
        if !fence(i) {
            i += 1;
            continue;
        }
        let Some(close) = (i + 4..chars.len()).find(|&k| fence(k)) else {
            break;
        };
        out.push((false, &chars[from..i]));
        let mut inner = &chars[i + 3..close];
        while let [first, rest @ ..] = inner
            && *first == '\n'
        {
            inner = rest;
        }
        while let [rest @ .., last] = inner
            && *last == '\n'
        {
            inner = rest;
        }
        out.push((true, inner));
        from = close + 3;
        i = from;
    }
    out.push((false, &chars[from..]));
    out
}

fn links(chars: &[char]) -> Vec<(bool, &[char])> {
    let allowed = |c: char| !c.is_whitespace() && !"<>\"'".contains(c);
    let ends = |c: char| allowed(c) && !".,;:!?)]".contains(c);
    let starts = |i: usize| {
        let at = |s: &str| {
            chars
                .get(i..i + s.len())
                .is_some_and(|w| w.iter().copied().eq(s.chars()))
        };
        if at(HTTPS) {
            Some(i + HTTPS.len())
        } else if at(HTTP) {
            Some(i + HTTP.len())
        } else {
            None
        }
    };
    let mut out = Vec::new();
    let (mut from, mut i) = (0, 0);
    while i < chars.len() {
        if let Some(rest) = starts(i) {
            let run = chars[rest..].iter().take_while(|&&c| allowed(c)).count();
            if let Some(last) = (rest + 1..rest + run).rev().find(|&k| ends(chars[k])) {
                out.push((false, &chars[from..i]));
                out.push((true, &chars[i..=last]));
                from = last + 1;
                i = from;
                continue;
            }
        }
        i += 1;
    }
    out.push((false, &chars[from..]));
    out
}

fn mark(mut toks: Vec<Tok>, mark: char, style: Style) -> Vec<Tok> {
    for (open, close) in pairs(&toks, mark) {
        toks[open] = Tok::Open(style);
        toks[close] = Tok::Close(style);
    }
    toks
}

fn entity(style: Style, offset: i32, length: i32) -> tl::enums::MessageEntity {
    match style {
        Style::Bold => tl::types::MessageEntityBold { offset, length }.into(),
        Style::Italic => tl::types::MessageEntityItalic { offset, length }.into(),
        Style::Strike => tl::types::MessageEntityStrike { offset, length }.into(),
        Style::Code => tl::types::MessageEntityCode { offset, length }.into(),
        Style::Pre => tl::types::MessageEntityPre {
            offset,
            length,
            language: String::new(),
        }
        .into(),
    }
}

fn entities_of(toks: &[Tok]) -> Option<(String, Vec<tl::enums::MessageEntity>)> {
    let mut text = String::new();
    let mut at = 0i32;
    let mut open: Vec<(Style, i32, usize)> = Vec::new();
    let mut found = Vec::new();
    for tok in toks {
        match *tok {
            Tok::C(c) => {
                text.push(c);
                at += i32::try_from(c.len_utf16()).unwrap_or(2);
            }
            Tok::Open(style) => open.push((style, at, open.len() + found.len())),
            Tok::Close(style) => {
                let (was, start, order) = open.pop()?;
                if was != style {
                    return None;
                }
                if at > start {
                    found.push((start, at - start, order, style));
                }
            }
        }
    }
    if !open.is_empty() {
        return None;
    }
    found.sort_by_key(|&(offset, length, order, _)| (offset, -length, order));
    Some((
        text,
        found
            .into_iter()
            .map(|(offset, length, _, style)| entity(style, offset, length))
            .collect(),
    ))
}
