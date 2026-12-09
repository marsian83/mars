//! Text styles, both ways. Telegram keeps a message's bold, italic, code… as entities beside
//! its plain text (offsets and lengths in UTF-16 code units); the shell reads the marks
//! people type in chat apps: *bold*, _italic_, ~struck~, `code`, ```a block```. Coming in,
//! the entities become those marks; going out, the marks become entities, by the same
//! rules the shell draws them by (look.py's markup()), so what you see as you type is what
//! arrives.

use anyhow::Result;
use grammers_client::message::{InputMessage, Message};
use grammers_tl_types as tl;

use super::{Tg, sync};

/// A message's text (or caption) with its styles written as marks.
pub fn text_of(message: &Message) -> String {
    marked(
        message.text(),
        message.fmt_entities().map_or(&[][..], Vec::as_slice),
    )
}

/// A text typed in the shell, as Telegram takes it: plain text and its entities.
pub fn input(text: &str) -> InputMessage {
    let (plain, entities) = parse(text);
    InputMessage::new().text(plain).fmt_entities(entities)
}

/// Sends a text typed in the shell, styled; returns the new message's id.
pub async fn send(
    tg: &Tg,
    chat: &str,
    text: &str,
    reply_to: &str,
    preview: bool,
) -> Result<String> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let (plain, mut entities) = parse(text);
    let plain = mention(tg, &plain, &mut entities).await;
    let mut sent = match super::stories::answered(tg, chat, reply_to).await {
        Some(story) => {
            super::stories::reply(client, peer, plain, entities.clone(), story, preview).await?
        }
        None => {
            let message = InputMessage::new()
                .text(plain)
                .fmt_entities(entities.clone())
                .reply_to(tg.reply_in(chat, reply_to))
                .link_preview(preview);
            client.send_message(peer, message).await?
        }
    };
    // (Telegram's short answer to a send leaves out the entities it took as they were)
    if let tl::enums::Message::Message(raw) = &mut sent.raw
        && raw.entities.as_ref().is_none_or(Vec::is_empty)
        && !entities.is_empty()
    {
        raw.entities = Some(entities);
    }
    Ok(tg.sent(&sent).await)
}

/// The "@" and a member's id the shell writes for a mention it was given (as WhatsApp
/// writes one), as Telegram writes it: their name, linked to them. Ids that aren't someone
/// known stay as typed.
async fn mention(tg: &Tg, plain: &str, entities: &mut Vec<tl::enums::MessageEntity>) -> String {
    let mut out = plain.to_string();
    // (from the end, so what's before a change stays where it was)
    for (start, end) in mention_spans(plain).into_iter().rev() {
        let id = &plain[start + 1..end];
        let Ok(peer) = sync::peer_ref(tg, id).await else {
            continue;
        };
        if sync::is_group(peer.id) {
            continue;
        }
        let name = tg.store.name_of(id, "", true);
        if name.trim().is_empty()
            || name
                .trim_start_matches('+')
                .chars()
                .all(|c| c.is_ascii_digit() || c == ' ')
        {
            continue;
        }
        let at = utf16(&out[..start]);
        let (was, now) = (utf16(&out[start..end]), utf16(&name));
        shift(entities, at, was, now);
        out.replace_range(start..end, &name);
        entities.push(
            tl::types::InputMessageEntityMentionName {
                offset: at,
                length: now,
                user_id: peer.into(),
            }
            .into(),
        );
    }
    entities.sort_by_key(|e| span(e).map_or(0, |(offset, _)| offset));
    out
}

/// Where "@" and digits stand on their own (byte ranges, the "@" included).
fn mention_spans(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices('@') {
        let digits = text[start + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let end = start + 1 + digits;
        let alone = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word(c))
            && text[end..].chars().next().is_none_or(|c| !is_word(c));
        if digits >= 5 && alone {
            found.push((start, end));
        }
    }
    found
}

fn utf16(text: &str) -> i32 {
    text.encode_utf16().count() as i32
}

/// An entity's (offset, length), for the kinds parse() makes.
fn span(entity: &tl::enums::MessageEntity) -> Option<(i32, i32)> {
    use tl::enums::MessageEntity as E;
    match entity {
        E::Bold(e) => Some((e.offset, e.length)),
        E::Italic(e) => Some((e.offset, e.length)),
        E::Strike(e) => Some((e.offset, e.length)),
        E::Code(e) => Some((e.offset, e.length)),
        E::Pre(e) => Some((e.offset, e.length)),
        E::InputMessageEntityMentionName(e) => Some((e.offset, e.length)),
        _ => None,
    }
}

/// The entities after a piece of text `was` long at `at` that's `now` long instead: ones
/// after it move, ones around it grow or shrink.
fn shift(entities: &mut [tl::enums::MessageEntity], at: i32, was: i32, now: i32) {
    use tl::enums::MessageEntity as E;
    let delta = now - was;
    for entity in entities.iter_mut() {
        let (offset, length) = match entity {
            E::Bold(e) => (&mut e.offset, &mut e.length),
            E::Italic(e) => (&mut e.offset, &mut e.length),
            E::Strike(e) => (&mut e.offset, &mut e.length),
            E::Code(e) => (&mut e.offset, &mut e.length),
            E::Pre(e) => (&mut e.offset, &mut e.length),
            E::InputMessageEntityMentionName(e) => (&mut e.offset, &mut e.length),
            _ => continue,
        };
        if *offset >= at + was {
            *offset += delta;
        } else if *offset <= at && *offset + *length >= at + was {
            *length += delta;
        }
    }
}

// Coming in.

/// A word's letter, as the shell's patterns know one (Python's `\w`).
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where each UTF-16 offset of the text falls, in bytes (the end included). An offset in
/// the middle of a character (half of an emoji) falls at its start.
fn byte_offsets(text: &str) -> Vec<usize> {
    let mut at = Vec::with_capacity(text.len() + 1);
    for (i, c) in text.char_indices() {
        at.extend(std::iter::repeat_n(i, c.len_utf16()));
    }
    at.push(text.len());
    at
}

/// The same address, written with or without its scheme or a closing slash.
fn same_address(shown: &str, url: &str) -> bool {
    let bare = |s: &str| {
        let s = s.trim().to_lowercase();
        let s = s
            .strip_prefix("https://")
            .or_else(|| s.strip_prefix("http://"))
            .map(str::to_string)
            .unwrap_or(s);
        s.trim_end_matches('/').to_string()
    };
    bare(shown) == bare(url)
}

/// The parts of `start..end` to mark: without line breaks (a mark ends with its line),
/// without `holes` (code, links: the shell marks nothing inside those), cut where a link's
/// address is written in (`cuts`); each trimmed of spaces (marks hug their text).
fn pieces(
    text: &str,
    start: usize,
    end: usize,
    holes: &[(usize, usize)],
    cuts: &[usize],
) -> Vec<(usize, usize)> {
    let mut points = vec![start, end];
    for &(a, b) in holes {
        if a < end && b > start {
            points.extend([a.max(start), b.min(end)]);
        }
    }
    points.extend(cuts.iter().copied().filter(|&p| p > start && p < end));
    for (i, c) in text[start..end].char_indices() {
        if c == '\n' {
            points.extend([start + i, start + i + 1]);
        }
    }
    points.sort_unstable();
    points.dedup();
    points
        .windows(2)
        .map(|w| (w[0], w[1]))
        .filter(|&(a, b)| !holes.iter().any(|&(x, y)| a >= x && b <= y))
        .filter_map(|(a, b)| {
            let piece = &text[a..b];
            let a = a + (piece.len() - piece.trim_start().len());
            let b = b - (piece.len() - piece.trim_end().len());
            (a < b).then_some((a, b))
        })
        .collect()
}

/// Whether a mark around `a..b` is drawn by the shell: nothing of its own kind inside, and
/// no letter (nor the same mark) right outside it.
fn hugs(text: &str, a: usize, b: usize, mark: char) -> bool {
    let apart = |c: Option<char>| c.is_none_or(|c| !is_word(c) && c != mark);
    !text[a..b].contains(mark)
        && apart(text[..a].chars().next_back())
        && apart(text[b..].chars().next())
}

/// The text with its entities written in as marks. Styles the shell has no mark for
/// (underline, spoiler) stay plain; a link under other words is written after them, in
/// brackets.
pub fn marked(text: &str, entities: &[tl::enums::MessageEntity]) -> String {
    use tl::enums::MessageEntity as E;
    if entities.is_empty() {
        return text.to_string();
    }
    let at = byte_offsets(text);
    let last = at.len() - 1;
    let range = |offset: i32, length: i32| {
        let start = usize::try_from(offset).unwrap_or(0).min(last);
        let end = start
            .saturating_add(usize::try_from(length).unwrap_or(0))
            .min(last);
        (at[start], at[end])
    };
    // Code and blocks first: nothing inside them is marked.
    let mut code: Vec<(usize, usize, &str)> = Vec::new();
    let mut links: Vec<(usize, usize)> = Vec::new();
    let mut styled: Vec<((usize, usize), char)> = Vec::new();
    let mut addresses: Vec<(usize, &str)> = Vec::new();
    for entity in entities {
        match entity {
            E::Bold(e) => styled.push((range(e.offset, e.length), '*')),
            E::Italic(e) => styled.push((range(e.offset, e.length), '_')),
            E::Strike(e) => styled.push((range(e.offset, e.length), '~')),
            E::Code(e) => {
                let (a, b) = range(e.offset, e.length);
                code.push((
                    a,
                    b,
                    if text[a..b].contains('\n') {
                        "```"
                    } else {
                        "`"
                    },
                ));
            }
            E::Pre(e) => {
                let (a, b) = range(e.offset, e.length);
                code.push((a, b, "```"));
            }
            E::Url(e) => links.push(range(e.offset, e.length)),
            E::TextUrl(e) => {
                let (a, b) = range(e.offset, e.length);
                if !same_address(&text[a..b], &e.url) {
                    addresses.push((b, e.url.as_str()));
                }
            }
            _ => {}
        }
    }
    // (rank: closing marks, then an address, then opening marks; the inner closes first)
    let mut writes: Vec<(usize, u8, i64, String)> = Vec::new();
    let mut kept: Vec<(usize, usize)> = Vec::new();
    for (i, &(a, b, fence)) in code.iter().enumerate() {
        let inner = &text[a..b];
        let (a, b) = if fence == "`" {
            (
                a + inner.len() - inner.trim_start().len(),
                b - (inner.len() - inner.trim_end().len()),
            )
        } else {
            (a, b)
        };
        let fits = if fence == "`" {
            a < b && hugs(text, a, b, '`')
        } else {
            a < b && !text[a..b].contains("```")
        };
        if !fits || kept.iter().any(|&(x, y)| a < y && b > x) {
            continue;
        }
        kept.push((a, b));
        let order = i64::try_from(i).unwrap_or(0);
        writes.push((a, 2, -((b - a) as i64) * 1024 + order, fence.to_string()));
        writes.push((b, 0, ((b - a) as i64) * 1024 - order, fence.to_string()));
    }
    let mut holes = kept.clone();
    holes.extend(&links);
    let cuts: Vec<usize> = addresses.iter().map(|&(at, _)| at).collect();
    for (i, &((start, end), mark)) in styled.iter().enumerate() {
        for (a, b) in pieces(text, start, end, &holes, &cuts) {
            if !hugs(text, a, b, mark) {
                continue;
            }
            let order = i64::try_from(code.len() + i).unwrap_or(0);
            writes.push((a, 2, -((b - a) as i64) * 1024 + order, mark.to_string()));
            writes.push((b, 0, ((b - a) as i64) * 1024 - order, mark.to_string()));
        }
    }
    for &(at, url) in &addresses {
        if !kept.iter().any(|&(x, y)| at > x && at < y) {
            writes.push((at, 1, 0, format!(" ({url})")));
        }
    }
    writes.sort_by_key(|w| (w.0, w.1, w.2));
    let mut out = String::with_capacity(text.len() + writes.len() * 2);
    let mut from = 0;
    for (at, _, _, what) in writes {
        out.push_str(&text[from..at]);
        out.push_str(&what);
        from = at;
    }
    out.push_str(&text[from..]);
    out
}

// Going out.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Bold,
    Italic,
    Strike,
    Code,
    Pre,
}

/// The text as it is read: characters, and where a style starts and ends (to a mark of
/// the same kind next to it, these are neither letters nor spaces, as tags are to the shell).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok {
    C(char),
    Open(Style),
    Close(Style),
}

fn is_space(tok: Option<&Tok>) -> bool {
    matches!(tok, Some(Tok::C(c)) if c.is_whitespace())
}

/// Where `mark` pairs up around some text, as the shell's pattern finds them, left to right:
/// `(?<![\w m])m(?=\S)([^m\n]+?)(?<=\S)m(?![\w m])`.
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
            // (the first mark after it closes it, if anything does: none can be inside)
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

/// The text split into ```blocks``` and what's between them (a block's own line breaks at
/// its ends dropped, as the shell shows it).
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

/// The text split into links (http and https addresses, as the shell finds them) and what's
/// between them.
fn links(chars: &[char]) -> Vec<(bool, &[char])> {
    let allowed = |c: char| !c.is_whitespace() && !"<>\"'".contains(c);
    let ends = |c: char| allowed(c) && !".,;:!?)]".contains(c);
    let starts = |i: usize| {
        let at = |s: &str| {
            chars
                .get(i..i + s.len())
                .is_some_and(|w| w.iter().copied().eq(s.chars()))
        };
        if at("https://") {
            Some(i + 8)
        } else if at("http://") {
            Some(i + 7)
        } else {
            None
        }
    };
    let mut out = Vec::new();
    let (mut from, mut i) = (0, 0);
    while i < chars.len() {
        if let Some(rest) = starts(i) {
            let run = chars[rest..].iter().take_while(|&&c| allowed(c)).count();
            // (at least one character, then one a link can end with)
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

/// Marks of one kind made into where their style starts and ends.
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

/// The plain text and its entities; None when styles cross (*a _b* c_), which the shell
/// shows as typed.
fn entities_of(toks: &[Tok]) -> Option<(String, Vec<tl::enums::MessageEntity>)> {
    let mut text = String::new();
    let mut at = 0i32;
    // (each with the order it opened in: of two over the same text, the outer one first)
    let mut open: Vec<(Style, i32, usize)> = Vec::new();
    let mut found = Vec::new();
    for tok in toks {
        match *tok {
            Tok::C(c) => {
                text.push(c);
                at += c.len_utf16() as i32;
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

/// A text typed with marks, as plain text and Telegram's entities (offsets in UTF-16).
pub fn parse(text: &str) -> (String, Vec<tl::enums::MessageEntity>) {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::with_capacity(chars.len());
    for (block, piece) in blocks(&chars) {
        if block {
            toks.push(Tok::Open(Style::Pre));
            toks.extend(piece.iter().map(|&c| Tok::C(c)));
            toks.push(Tok::Close(Style::Pre));
            continue;
        }
        for (link, part) in links(piece) {
            let part: Vec<Tok> = part.iter().map(|&c| Tok::C(c)).collect();
            if link {
                toks.extend(part);
                continue;
            }
            // `code` before the marks: what's inside it stays as typed, and marks pair
            // only between two pieces of code
            let mut from = 0;
            let mut bits: Vec<(bool, &[Tok])> = Vec::new();
            for (open, close) in pairs(&part, '`') {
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
                for (m, style) in [
                    ('*', Style::Bold),
                    ('_', Style::Italic),
                    ('~', Style::Strike),
                ] {
                    bit = mark(bit, m, style);
                }
                toks.extend(bit);
            }
        }
    }
    entities_of(&toks).unwrap_or_else(|| (text.to_string(), Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mention_given_by_the_shell_is_found_and_the_styles_around_it_follow() {
        assert_eq!(
            mention_spans("hi @123456789, and @12 or mail@99999 @555555x"),
            vec![(3, 13)]
        );
        // "*hi @123456789* ok" → "hi Alice ok", bold over "hi Alice"
        let (plain, mut entities) = parse("*hi @123456789* there *x*");
        let (start, end) = mention_spans(&plain)[0];
        let at = utf16(&plain[..start]);
        shift(&mut entities, at, utf16(&plain[start..end]), 4);
        assert_eq!(span(&entities[0]), Some((0, 7)));
        assert_eq!(span(&entities[1]), Some((14, 1)));
    }
    use tl::enums::MessageEntity as E;

    fn bold(offset: i32, length: i32) -> E {
        tl::types::MessageEntityBold { offset, length }.into()
    }
    fn italic(offset: i32, length: i32) -> E {
        tl::types::MessageEntityItalic { offset, length }.into()
    }
    fn code(offset: i32, length: i32) -> E {
        tl::types::MessageEntityCode { offset, length }.into()
    }
    fn pre(offset: i32, length: i32) -> E {
        tl::types::MessageEntityPre {
            offset,
            length,
            language: String::new(),
        }
        .into()
    }
    fn strike(offset: i32, length: i32) -> E {
        tl::types::MessageEntityStrike { offset, length }.into()
    }
    fn link(offset: i32, length: i32, url: &str) -> E {
        tl::types::MessageEntityTextUrl {
            offset,
            length,
            url: url.to_string(),
        }
        .into()
    }

    #[test]
    fn marks_become_entities() {
        assert_eq!(parse("*bold*"), ("bold".to_string(), vec![bold(0, 4)]));
        assert_eq!(
            parse("a *b* _c_ ~d~"),
            (
                "a b c d".to_string(),
                vec![bold(2, 1), italic(4, 1), strike(6, 1)]
            )
        );
        assert_eq!(
            parse("*_both_*"),
            ("both".to_string(), vec![bold(0, 4), italic(0, 4)])
        );
        assert_eq!(
            parse("say `x = *1*`"),
            ("say x = *1*".to_string(), vec![code(4, 7)])
        );
        assert_eq!(
            parse("```\nfn main() {}\n```"),
            ("fn main() {}".to_string(), vec![pre(0, 12)])
        );
        assert_eq!(
            parse("a ```*b*``` c"),
            ("a *b* c".to_string(), vec![pre(2, 3)])
        );
    }

    #[test]
    fn offsets_are_utf16() {
        // 👋 is two UTF-16 units, é one
        assert_eq!(
            parse("hi 👋 *you*"),
            ("hi 👋 you".to_string(), vec![bold(6, 3)])
        );
        assert_eq!(parse("é👋*🎉x*"), ("é👋🎉x".to_string(), vec![bold(3, 3)]));
        assert_eq!(parse("👍`👎`"), ("👍👎".to_string(), vec![code(2, 2)]));
    }

    #[test]
    fn what_the_shell_leaves_alone_stays_plain() {
        let plain = |text: &str| assert_eq!(parse(text), (text.to_string(), vec![]), "{text}");
        plain("snake_case_name");
        plain("2 * 3 * 4");
        plain("* not bold*");
        plain("*a\nb*");
        plain("https://example.com/a_b_c_d");
        plain("**");
        // marks that cross are shown as typed: sent the same way
        plain("*a _b* c_");
        assert_eq!(
            parse("see https://x.com/*a* and *b*"),
            ("see https://x.com/*a* and b".to_string(), vec![bold(26, 1)])
        );
    }

    #[test]
    fn entities_become_marks() {
        assert_eq!(marked("bold rest", &[bold(0, 5)]), "*bold* rest");
        assert_eq!(marked("a b c", &[bold(0, 5), italic(2, 1)]), "*a _b_ c*");
        assert_eq!(marked("both", &[bold(0, 4), italic(0, 4)]), "*_both_*");
        assert_eq!(marked("one\ntwo", &[bold(0, 7)]), "*one*\n*two*");
        assert_eq!(marked("say x", &[code(4, 1)]), "say `x`");
        assert_eq!(marked("a\nb", &[code(0, 3)]), "```a\nb```");
        assert_eq!(marked("fn x", &[pre(0, 4), bold(0, 2)]), "```fn x```");
        assert_eq!(marked("gone", &[strike(0, 4)]), "~gone~");
        // inside a word the shell wouldn't draw it: left plain
        assert_eq!(marked("unbelievable", &[bold(2, 6)]), "unbelievable");
        // underline and spoilers have no mark
        let underline: E = tl::types::MessageEntityUnderline {
            offset: 0,
            length: 2,
        }
        .into();
        assert_eq!(marked("hi", &[underline]), "hi");
    }

    #[test]
    fn entity_offsets_are_utf16() {
        assert_eq!(marked("👋 hi", &[bold(3, 2)]), "👋 *hi*");
        assert_eq!(marked("é👋🎉x", &[bold(3, 3)]), "é👋*🎉x*");
        // (one cut through an emoji's middle falls at its start)
        assert_eq!(marked("👋x", &[italic(1, 2)]), "_👋x_");
    }

    #[test]
    fn links_under_words_are_written_after_them() {
        assert_eq!(
            marked("see site now", &[link(4, 4, "https://e.com")]),
            "see site (https://e.com) now"
        );
        assert_eq!(
            marked("https://e.com/", &[link(0, 14, "https://e.com")]),
            "https://e.com/"
        );
        assert_eq!(marked("e.com", &[link(0, 5, "http://e.com/")]), "e.com");
        // (a style around it ends before the address and goes on after it)
        assert_eq!(
            marked("a site b", &[bold(0, 8), link(2, 4, "https://e.com")]),
            "*a site* (https://e.com) *b*"
        );
    }

    #[test]
    fn round_trips() {
        for (text, entities) in [
            ("plain words", vec![]),
            ("hi 👋 you there", vec![bold(6, 3), italic(10, 5)]),
            ("say x = 1 and go", vec![code(4, 5), strike(14, 2)]),
        ] {
            let typed = marked(text, &entities);
            assert_eq!(parse(&typed), (text.to_string(), entities), "{typed}");
        }
    }
}
