use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::field::TextField;

const FIELD_MARK: &str = "> ";

#[must_use]
pub(super) fn labelled_field(
    label: &str,
    field: &TextField,
    masked: bool,
    placeholder: Option<&str>,
    note: Option<(String, Tone)>,
) -> Row {
    let value = match placeholder.filter(|_| field.is_empty()) {
        Some(placeholder) => Piece::new(placeholder, Tone::Quiet),
        None => Piece::new(&field.shown(masked), Tone::Plain),
    };
    let cursor = FIELD_MARK.len() + field.cursor_column(masked);
    let mut paras = vec![
        Para::text(label, Tone::Strong),
        Para::of(vec![Piece::new(FIELD_MARK, Tone::Strong), value]).field(Some(cursor)),
    ];
    if let Some((note, tone)) = note {
        paras.push(Para::text(&note, tone));
    }
    Row::of(paras)
}
