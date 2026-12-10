mod page;
mod qr;
mod wrap;

use std::ops::Range;

use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::text::Span;

pub(crate) use page::Dots;
pub(crate) use page::Hint;
pub(crate) use page::Page;
pub(crate) use page::Para;
pub(crate) use page::Piece;
pub(crate) use page::Row;
pub(crate) use page::Status;
pub(crate) use page::Tone;
pub(crate) use qr::qr_rows;
use wrap::Spot;
use wrap::style_of;
use wrap::width_of;
use wrap::wrap;

use crate::look::Look;
use crate::words::common;

const INSET: u16 = 2;
const TOP_ROWS: u16 = 2;
const SIDE_GAP: u16 = 2;
const LEAST_TEXT_WIDTH: u16 = 30;
const HINT_GAP: &str = "   ";
const FOCUS_MARK: &str = ">";

struct Body {
    lines: Vec<Line<'static>>,
    focus: Option<Range<usize>>,
    cursor: Option<Spot>,
}

pub(crate) fn render(page: &Page, area: Rect, buffer: &mut Buffer, look: Look) -> Option<Position> {
    let width = area.width.saturating_sub(2 * INSET);
    let left = area.x + INSET;
    let footer_y = area.bottom().saturating_sub(1);
    header(page, area, buffer, look);
    footer(page, Rect::new(left, footer_y, width, 1), buffer, look);
    let status = page
        .status
        .as_ref()
        .map(|status| wrap(&Para::text(&status.text, status.tone), width, look).lines)
        .unwrap_or_default();
    let status_y = footer_y.saturating_sub(u16::try_from(status.len()).unwrap_or(u16::MAX));
    for (at, line) in (status_y..).zip(&status) {
        buffer.set_line(left, at, line, width);
    }
    let top = area.y + TOP_ROWS;
    let text_bottom = status_y.saturating_sub(1).max(top);
    let side_width = page
        .picture
        .iter()
        .map(|line| width_of(line))
        .max()
        .unwrap_or(0);
    let side_rows = u16::try_from(page.picture.len()).unwrap_or(u16::MAX);
    let side_fits = look.unicode
        && side_width > 0
        && side_width + SIDE_GAP + LEAST_TEXT_WIDTH <= width
        && top + side_rows <= text_bottom;
    let text_width = if side_fits {
        let side_x = left + width - side_width;
        for (at, line) in (top..).zip(&page.picture) {
            buffer.set_string(side_x, at, line, Style::new());
        }
        width - side_width - SIDE_GAP
    } else {
        width
    };
    let mut y = top;
    for (text, tone) in [(&page.title, Tone::Strong), (&page.line, Tone::Plain)] {
        if text.is_empty() {
            continue;
        }
        for line in wrap(&Para::text(text, tone), text_width, look).lines {
            if y < text_bottom {
                buffer.set_line(left, y, &line, text_width);
            }
            y += 1;
        }
    }
    let body_top = if y > top { y + 1 } else { y };
    let body = Rect::new(
        left,
        body_top,
        text_width,
        text_bottom.saturating_sub(body_top),
    );
    let cursor = draw_body(&lay_rows(&page.rows, text_width, look), body, buffer);
    look.settle(buffer);
    cursor
}

fn header(page: &Page, area: Rect, buffer: &mut Buffer, look: Look) {
    let left = area.x + INSET;
    buffer.set_string(
        left,
        area.y,
        common::WINDOW_TITLE,
        style_of(Tone::Strong, look),
    );
    let Some(dots) = page.dots else {
        return;
    };
    let row: Vec<&str> = (0..dots.count)
        .map(|at| if at == dots.at { "•" } else { "·" })
        .collect();
    let row = row.join(" ");
    let x = area
        .right()
        .saturating_sub(INSET)
        .saturating_sub(width_of(&row));
    buffer.set_string(x, area.y, row, Style::new());
}

fn footer(page: &Page, area: Rect, buffer: &mut Buffer, look: Look) {
    let mut spans: Vec<Span<'static>> = Vec::new();
    for hint in &page.hints {
        if !spans.is_empty() {
            spans.push(Span::raw(HINT_GAP));
        }
        spans.extend(hint_spans(hint, look));
    }
    buffer.set_line(area.x, area.y, &Line::from(spans), area.width);
    let Some(next) = &page.next else {
        return;
    };
    let next_line = Line::from(hint_spans(next, look).to_vec());
    let next_width = u16::try_from(next_line.width()).unwrap_or(u16::MAX);
    let x = area.right().saturating_sub(next_width);
    buffer.set_line(x, area.y, &next_line, next_width);
}

fn hint_spans(hint: &Hint, look: Look) -> [Span<'static>; 2] {
    let label_tone = if hint.on { Tone::Plain } else { Tone::Quiet };
    [
        Span::styled(format!("{} ", hint.key), style_of(Tone::Strong, look)),
        Span::styled(hint.label.clone(), style_of(label_tone, look)),
    ]
}

fn lay_rows(rows: &[Row], width: u16, look: Look) -> Body {
    let mut body = Body {
        lines: Vec::new(),
        focus: None,
        cursor: None,
    };
    for row in rows {
        let start = body.lines.len();
        for para in &row.paras {
            let wrapped = wrap(para, width, look);
            if let Some(spot) = wrapped.cursor.filter(|_| row.focused) {
                body.cursor = Some(Spot {
                    line: body.lines.len() + spot.line,
                    column: spot.column,
                });
            }
            body.lines.extend(wrapped.lines);
        }
        if row.focused {
            if let Some(first) = body.lines.get_mut(start) {
                reverse_after_indent(first);
            }
            body.focus = Some(start..body.lines.len());
        }
    }
    body
}

fn reverse_after_indent(line: &mut Line<'static>) {
    for span in line.spans.iter_mut().skip(1) {
        span.style = span.style.add_modifier(Modifier::REVERSED);
    }
}

fn draw_body(body: &Body, area: Rect, buffer: &mut Buffer) -> Option<Position> {
    let height = usize::from(area.height);
    let mut offset = 0;
    if let Some(focus) = &body.focus {
        if focus.end > height {
            offset = focus.end - height;
        }
        offset = offset.min(focus.start);
    }
    for (y, line) in (area.y..area.bottom()).zip(body.lines.iter().skip(offset)) {
        buffer.set_line(area.x, y, line, area.width);
    }
    if let Some(focus) = body.focus.as_ref().filter(|focus| focus.start >= offset) {
        let mark_y = area.y + u16::try_from(focus.start - offset).unwrap_or(u16::MAX);
        if mark_y < area.bottom() {
            buffer.set_string(
                area.x.saturating_sub(INSET),
                mark_y,
                FOCUS_MARK,
                Style::new(),
            );
        }
    }
    let cursor = body.cursor?;
    let line = cursor.line.checked_sub(offset)?;
    let y = area.y + u16::try_from(line).ok()?;
    (y < area.bottom()).then(|| Position::new(area.x + cursor.column, y))
}
