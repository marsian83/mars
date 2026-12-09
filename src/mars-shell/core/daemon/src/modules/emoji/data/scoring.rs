use super::Emoji;
use crate::util::py;

const USE_HALF_LIFE_SECONDS: f64 = 3.0 * 86400.0;
const NAME_WORD_POINTS: usize = 0;
const TAG_WORD_POINTS: usize = 1;
const NAME_PREFIX_POINTS: usize = 2;
const TAG_PREFIX_POINTS: usize = 3;
const ANYWHERE_POINTS: usize = 6;

fn term_points(emoji: &Emoji, term: &str) -> Option<usize> {
    if emoji.name_words.iter().any(|word| word == term) {
        Some(NAME_WORD_POINTS)
    } else if emoji.tag_words.iter().any(|word| word == term) {
        Some(TAG_WORD_POINTS)
    } else if emoji.name_words.iter().any(|word| word.starts_with(term)) {
        Some(NAME_PREFIX_POINTS)
    } else if emoji.tag_words.iter().any(|word| word.starts_with(term)) {
        Some(TAG_PREFIX_POINTS)
    } else if emoji.hay.contains(term) {
        Some(ANYWHERE_POINTS)
    } else {
        None
    }
}

#[must_use]
pub(crate) fn score(emoji: &Emoji, terms: &[String]) -> Option<usize> {
    let mut total = emoji.name_words.len();
    for term in terms {
        total += term_points(emoji, term)?;
    }
    Some(total)
}

#[must_use]
pub(crate) fn frecency(stamps: &[f64], now: f64) -> f64 {
    py::sum(
        stamps
            .iter()
            .map(|stamp| 0.5f64.powf((now - stamp) / USE_HALF_LIFE_SECONDS)),
    )
}
