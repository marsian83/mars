use grammers_client::message::Message;
use grammers_tl_types as tl;

use super::parse::is_word;

const INLINE_FENCE: &str = "`";
const BLOCK_FENCE: &str = "```";
const RANK_CLOSE: u8 = 0;
const RANK_ADDRESS: u8 = 1;
const RANK_OPEN: u8 = 2;
const ORDER_WEIGHT: i64 = 1024;

type Write = (usize, u8, i64, String);

struct Spans<'a> {
    code: Vec<(usize, usize, &'static str)>,
    links: Vec<(usize, usize)>,
    styled: Vec<((usize, usize), char)>,
    addresses: Vec<(usize, &'a str)>,
}

pub(in crate::telegram) fn text_of(message: &Message) -> String {
    marked(
        message.text(),
        message.fmt_entities().map_or(&[][..], Vec::as_slice),
    )
}

pub(in crate::telegram) fn marked(text: &str, entities: &[tl::enums::MessageEntity]) -> String {
    if entities.is_empty() {
        return text.to_string();
    }
    let spans = collect(text, entities);
    let (mut writes, kept) = code_writes(text, &spans.code);
    let mut holes = kept.clone();
    holes.extend(&spans.links);
    writes.extend(style_writes(text, &spans, &holes));
    writes.extend(address_writes(&spans.addresses, &kept));
    render(text, writes)
}

fn byte_offsets(text: &str) -> Vec<usize> {
    let mut at = Vec::with_capacity(text.len() + 1);
    for (i, c) in text.char_indices() {
        at.extend(std::iter::repeat_n(i, c.len_utf16()));
    }
    at.push(text.len());
    at
}

fn byte_range(at: &[usize], offset: i32, length: i32) -> (usize, usize) {
    let last = at.len() - 1;
    let start = usize::try_from(offset).unwrap_or(0).min(last);
    let end = start
        .saturating_add(usize::try_from(length).unwrap_or(0))
        .min(last);
    (at[start], at[end])
}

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

fn hugs(text: &str, a: usize, b: usize, mark: char) -> bool {
    let apart = |c: Option<char>| c.is_none_or(|c| !is_word(c) && c != mark);
    !text[a..b].contains(mark)
        && apart(text[..a].chars().next_back())
        && apart(text[b..].chars().next())
}

fn collect<'a>(text: &str, entities: &'a [tl::enums::MessageEntity]) -> Spans<'a> {
    use tl::enums::MessageEntity as E;
    let at = byte_offsets(text);
    let range = |offset: i32, length: i32| byte_range(&at, offset, length);
    let mut spans = Spans {
        code: Vec::new(),
        links: Vec::new(),
        styled: Vec::new(),
        addresses: Vec::new(),
    };
    for entity in entities {
        match entity {
            E::Bold(e) => spans.styled.push((range(e.offset, e.length), '*')),
            E::Italic(e) => spans.styled.push((range(e.offset, e.length), '_')),
            E::Strike(e) => spans.styled.push((range(e.offset, e.length), '~')),
            E::Code(e) => {
                let (a, b) = range(e.offset, e.length);
                let fence = if text[a..b].contains('\n') {
                    BLOCK_FENCE
                } else {
                    INLINE_FENCE
                };
                spans.code.push((a, b, fence));
            }
            E::Pre(e) => {
                let (a, b) = range(e.offset, e.length);
                spans.code.push((a, b, BLOCK_FENCE));
            }
            E::Url(e) => spans.links.push(range(e.offset, e.length)),
            E::TextUrl(e) => {
                let (a, b) = range(e.offset, e.length);
                if !same_address(&text[a..b], &e.url) {
                    spans.addresses.push((b, e.url.as_str()));
                }
            }
            _ => {}
        }
    }
    spans
}

fn mark_writes(a: usize, b: usize, order: i64, mark: &str) -> [Write; 2] {
    let size = i64::try_from(b - a).unwrap_or(i64::MAX);
    [
        (a, RANK_OPEN, -size * ORDER_WEIGHT + order, mark.to_string()),
        (b, RANK_CLOSE, size * ORDER_WEIGHT - order, mark.to_string()),
    ]
}

fn code_bounds(text: &str, a: usize, b: usize, fence: &str) -> Option<(usize, usize)> {
    let inner = &text[a..b];
    if fence == INLINE_FENCE {
        let a = a + inner.len() - inner.trim_start().len();
        let b = b - (inner.len() - inner.trim_end().len());
        return (a < b && hugs(text, a, b, '`')).then_some((a, b));
    }
    (a < b && !inner.contains(BLOCK_FENCE)).then_some((a, b))
}

fn code_writes(text: &str, code: &[(usize, usize, &str)]) -> (Vec<Write>, Vec<(usize, usize)>) {
    let mut writes = Vec::new();
    let mut kept: Vec<(usize, usize)> = Vec::new();
    for (i, &(a, b, fence)) in code.iter().enumerate() {
        let Some((a, b)) = code_bounds(text, a, b, fence) else {
            continue;
        };
        if kept.iter().any(|&(x, y)| a < y && b > x) {
            continue;
        }
        kept.push((a, b));
        writes.extend(mark_writes(a, b, i64::try_from(i).unwrap_or(0), fence));
    }
    (writes, kept)
}

fn style_writes(text: &str, spans: &Spans, holes: &[(usize, usize)]) -> Vec<Write> {
    let cuts: Vec<usize> = spans.addresses.iter().map(|&(at, _)| at).collect();
    let mut writes = Vec::new();
    for (i, &((start, end), mark)) in spans.styled.iter().enumerate() {
        for (a, b) in pieces(text, start, end, holes, &cuts) {
            if !hugs(text, a, b, mark) {
                continue;
            }
            let order = i64::try_from(spans.code.len() + i).unwrap_or(0);
            writes.extend(mark_writes(a, b, order, &mark.to_string()));
        }
    }
    writes
}

fn address_writes(addresses: &[(usize, &str)], kept: &[(usize, usize)]) -> Vec<Write> {
    addresses
        .iter()
        .filter(|&&(at, _)| !kept.iter().any(|&(x, y)| at > x && at < y))
        .map(|&(at, url)| (at, RANK_ADDRESS, 0, format!(" ({url})")))
        .collect()
}

fn render(text: &str, mut writes: Vec<Write>) -> String {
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
