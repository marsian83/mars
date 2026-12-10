use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::text::Span;

use super::page::Flow;
use super::page::Para;
use super::page::Piece;
use super::page::Tone;
use crate::look::Look;

pub(super) struct Wrapped {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) cursor: Option<Spot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Spot {
    pub(super) line: usize,
    pub(super) column: u16,
}

#[must_use]
pub(super) fn style_of(tone: Tone, look: Look) -> Style {
    match tone {
        Tone::Plain => Style::new(),
        Tone::Strong => Style::new().add_modifier(Modifier::BOLD),
        Tone::Quiet if look.color => Style::new().add_modifier(Modifier::DIM),
        Tone::Quiet => Style::new(),
        Tone::Danger if look.color => Style::new().fg(Color::Red).add_modifier(Modifier::BOLD),
        Tone::Danger => Style::new().add_modifier(Modifier::BOLD),
    }
}

#[must_use]
pub(super) fn width_of(text: &str) -> u16 {
    u16::try_from(Span::raw(text).width()).unwrap_or(u16::MAX)
}

#[must_use]
pub(super) fn wrap(para: &Para, width: u16, look: Look) -> Wrapped {
    match para.flow {
        Flow::Wrap => Wrapped {
            lines: wrapped_lines(para, width, look),
            cursor: None,
        },
        Flow::KeepEnd => kept_end(para, width, look),
    }
}

enum Token {
    Word(Vec<(String, Tone)>),
    Gap(u16),
}

fn wrapped_lines(para: &Para, width: u16, look: Look) -> Vec<Line<'static>> {
    let first_room = width.saturating_sub(para.indent).max(1);
    let next_room = first_room.saturating_sub(para.hang).max(1);
    let mut lines: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    let mut used: u16 = 0;
    let mut gap: u16 = 0;
    for token in tokens_of(&para.pieces) {
        let parts = match token {
            Token::Gap(spaces) => {
                gap = gap.saturating_add(spaces);
                continue;
            }
            Token::Word(parts) => parts,
        };
        let room = if lines.len() == 1 {
            first_room
        } else {
            next_room
        };
        let word_width = parts
            .iter()
            .map(|(text, _)| width_of(text))
            .fold(0, u16::saturating_add);
        if used > 0 && used.saturating_add(gap).saturating_add(word_width) > room {
            lines.push(Vec::new());
            used = 0;
            gap = 0;
        }
        let current = lines
            .last_mut()
            .expect("there is always a line being filled");
        if gap > 0 && (used > 0 || current.is_empty()) {
            current.push(Span::raw(" ".repeat(usize::from(gap))));
            used = used.saturating_add(gap);
        }
        gap = 0;
        used = used.saturating_add(word_width);
        current.extend(
            parts
                .into_iter()
                .map(|(text, tone)| Span::styled(text, style_of(tone, look))),
        );
    }
    lines
        .into_iter()
        .enumerate()
        .map(|(at, spans)| {
            let lead = if at == 0 {
                para.indent
            } else {
                para.indent + para.hang
            };
            let mut spans_with_lead = vec![Span::raw(" ".repeat(usize::from(lead)))];
            spans_with_lead.extend(spans);
            Line::from(spans_with_lead)
        })
        .collect()
}

fn tokens_of(pieces: &[Piece]) -> Vec<Token> {
    let mut tokens = Vec::new();
    for piece in pieces {
        for shown in piece.text.chars() {
            if shown == ' ' {
                match tokens.last_mut() {
                    Some(Token::Gap(spaces)) => *spaces = spaces.saturating_add(1),
                    _ => tokens.push(Token::Gap(1)),
                }
                continue;
            }
            match tokens.last_mut() {
                Some(Token::Word(parts)) => match parts.last_mut() {
                    Some((text, tone)) if *tone == piece.tone => text.push(shown),
                    _ => parts.push((shown.to_string(), piece.tone)),
                },
                _ => tokens.push(Token::Word(vec![(shown.to_string(), piece.tone)])),
            }
        }
    }
    tokens
}

fn kept_end(para: &Para, width: u16, look: Look) -> Wrapped {
    let room = width.saturating_sub(para.indent).max(1);
    let mut spans = vec![Span::raw(" ".repeat(usize::from(para.indent)))];
    let mut dropped: u16 = 0;
    let mut overflow = para
        .pieces
        .iter()
        .map(|piece| width_of(&piece.text))
        .fold(0_u16, u16::saturating_add)
        .saturating_add(1)
        .saturating_sub(room);
    for piece in &para.pieces {
        let mut kept = String::new();
        for shown in piece.text.chars() {
            let shown_width = width_of(shown.encode_utf8(&mut [0; 4]));
            if overflow > 0 {
                overflow = overflow.saturating_sub(shown_width);
                dropped = dropped.saturating_add(shown_width);
                continue;
            }
            kept.push(shown);
        }
        spans.push(Span::styled(kept, style_of(piece.tone, look)));
    }
    let cursor = para.cursor.map(|column| Spot {
        line: 0,
        column: para.indent
            + u16::try_from(column)
                .unwrap_or(u16::MAX)
                .saturating_sub(dropped),
    });
    Wrapped {
        lines: vec![Line::from(spans)],
        cursor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line<'_>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn words_wrap_under_the_hanging_indent() {
        let para = Para::text("(*) Erase the whole disk and every file", Tone::Plain)
            .indented(2)
            .hanging(4);
        let wrapped = wrap(&para, 20, Look::PLAIN);
        assert_eq!(
            plain(&wrapped.lines),
            [
                "  (*) Erase the",
                "      whole disk and",
                "      every file"
            ]
        );
    }

    #[test]
    fn a_long_field_keeps_its_end_and_the_cursor_follows() {
        let para = Para::text("abcdefghij", Tone::Plain).field(Some(10));
        let wrapped = wrap(&para, 6, Look::PLAIN);
        assert_eq!(plain(&wrapped.lines), ["fghij"]);
        assert_eq!(wrapped.cursor, Some(Spot { line: 0, column: 5 }));
    }
}
