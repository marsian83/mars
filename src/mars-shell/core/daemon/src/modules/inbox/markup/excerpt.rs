use std::iter;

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
    let lowered_from: Vec<usize> = flat
        .iter()
        .enumerate()
        .flat_map(|(at, letter)| iter::repeat_n(at, letter.to_lowercase().len()))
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
    let Some(found) = found else {
        return escape(&piece(0, EXCERPT_AFTER));
    };
    let at = lowered_from.get(found).copied().unwrap_or(0);
    let end = lowered_from[..found + wanted.len()]
        .last()
        .map_or(0, |last| last + 1);
    let start = at.saturating_sub(EXCERPT_BEFORE);
    let ellipsis = if start > 0 { "…" } else { "" };
    let matched = piece(at, end);
    let after = piece(end, end + EXCERPT_AFTER);
    format!(
        "{}<b>{}</b>{}",
        escape(&format!("{ellipsis}{}", piece(start, at))),
        escape(&matched),
        escape(&after)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_after_letters_that_grow_in_lower_case_is_marked_whole() {
        assert_eq!(excerpt("İstanbul trip", "trip"), "İstanbul <b>trip</b>");
        assert_eq!(excerpt("İİİ trip plan", "TRIP"), "İİİ <b>trip</b> plan");
        assert_eq!(excerpt("İİ trip", "i\u{307}i\u{307}"), "<b>İİ</b> trip");
        assert_eq!(excerpt("İİ trip", "i"), "<b>İ</b>İ trip");
    }
}
