use std::sync::LazyLock;

use regex::Regex;

use super::super::look;
use crate::util::py;

const CODE_LOOK_BACK: usize = 5;
const CURRENCIES: [&str; 7] = ["₹", "rs", "rs.", "inr", "$", "€", "£"];
const CODE_WORDS: [&str; 10] = [
    "otp",
    "code",
    "passcode",
    "password",
    "verification",
    "verify",
    "one[- ]time",
    "2fa",
    "login",
    "sign[- ]in",
];

static CODE_WORD_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let mut patterns: Vec<Regex> = CODE_WORDS
        .iter()
        .map(|word| Regex::new(&format!("^(?i:{word})")).expect("a code word is a valid pattern"))
        .collect();
    patterns.push(Regex::new("^PIN").expect("PIN is a valid pattern"));
    patterns
});
static DECIMAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d$").expect("the decimal pattern is valid"));

fn decimal(c: char) -> bool {
    let mut buffer = [0; 4];
    DECIMAL.is_match(c.encode_utf8(&mut buffer))
}

fn says_code(text: &str) -> bool {
    let mut before: Option<char> = None;
    for (at, c) in text.char_indices() {
        if !before.is_some_and(look::word) {
            let rest = &text[at..];
            let found = CODE_WORD_PATTERNS.iter().any(|pattern| {
                pattern
                    .find(rest)
                    .is_some_and(|word| !rest[word.end()..].chars().next().is_some_and(look::word))
            });
            if found {
                return true;
            }
        }
        before = Some(c);
    }
    false
}

fn digits_end(chars: &[char], start: usize) -> Option<usize> {
    let ends_well = |end: usize| {
        let next = chars.get(end).copied();
        let after = chars.get(end + 1).copied();
        !(next.is_some_and(look::word)
            || matches!(next, Some('.' | ',')) && after.is_some_and(decimal))
    };
    let run = |from: usize, most: usize| {
        chars[from..]
            .iter()
            .take(most)
            .take_while(|&&c| decimal(c))
            .count()
    };
    let grouped = run(start, 3) == 3
        && matches!(chars.get(start + 3), Some('-' | ' '))
        && run(start + 4, 3) == 3;
    if grouped && ends_well(start + 7) {
        return Some(start + 7);
    }
    (4..=run(start, 8))
        .rev()
        .map(|length| start + length)
        .find(|&end| ends_well(end))
}

fn starts_digits(chars: &[char], start: usize) -> bool {
    let before = start.checked_sub(1).map(|i| chars[i]);
    let two_before = start.checked_sub(2).map(|i| chars[i]);
    !(before.is_some_and(look::word)
        || matches!(before, Some('.' | ',')) && two_before.is_some_and(decimal))
}

fn after_currency(chars: &[char], start: usize) -> bool {
    let before: String = chars[start.saturating_sub(CODE_LOOK_BACK)..start]
        .iter()
        .collect();
    let lowered = before.to_lowercase();
    let trimmed = lowered.trim_end_matches(py::space);
    CURRENCIES.iter().any(|sign| trimmed.ends_with(sign))
}

pub(crate) fn one_time_code(text: &str) -> Option<String> {
    if !says_code(text) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0;
    while start < chars.len() {
        let end = starts_digits(&chars, start)
            .then(|| digits_end(&chars, start))
            .flatten();
        let Some(end) = end else {
            start += 1;
            continue;
        };
        let digits: String = chars[start..end].iter().filter(|&&c| decimal(c)).collect();
        let year =
            digits.chars().count() == 4 && (digits.starts_with("19") || digits.starts_with("20"));
        if !after_currency(&chars, start) && !year {
            return Some(digits);
        }
        start = end;
    }
    None
}
