use super::escape;
use crate::util::py;

const EXCERPT_BEFORE: usize = 40;
const EXCERPT_AFTER: usize = 120;

pub(crate) fn excerpt(text: &str, query: &str) -> String {
    let flat: Vec<char> = py::split(text).join(" ").chars().collect();
    let lowered: Vec<char> = flat
        .iter()
        .collect::<String>()
        .to_lowercase()
        .chars()
        .collect();
    let wanted: Vec<char> = query.to_lowercase().chars().collect();
    let piece = |from: usize, to: usize| -> String {
        flat[from.min(flat.len())..to.min(flat.len())]
            .iter()
            .collect()
    };
    let found = if wanted.is_empty() {
        Some(0)
    } else {
        lowered
            .windows(wanted.len())
            .position(|w| w == wanted.as_slice())
    };
    let Some(at) = found else {
        return escape(&piece(0, EXCERPT_AFTER));
    };
    let start = at.saturating_sub(EXCERPT_BEFORE);
    let ellipsis = if start > 0 { "…" } else { "" };
    let query_length = query.chars().count();
    let matched = piece(at, at + query_length);
    let after = piece(at + query_length, at + query_length + EXCERPT_AFTER);
    format!(
        "{}<b>{}</b>{}",
        escape(&format!("{ellipsis}{}", piece(start, at))),
        escape(&matched),
        escape(&after)
    )
}
