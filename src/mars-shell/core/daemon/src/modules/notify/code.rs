use std::sync::LazyLock;

use regex::Regex;

const SPLIT_HALF: usize = 3;
const SPLIT_LENGTH: usize = 2 * SPLIT_HALF + 1;
const SHORTEST_RUN: usize = 4;
const LONGEST_RUN: usize = 8;
const LOOK_BACK: usize = 16;

static SAYS_IT_IS_A_CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(code|otp|passcode|password|verification|verify|2fa|pin|login|sign.?in|token)\b",
    )
    .expect("the pattern is valid")
});
static SAYS_IT_IS_ANOTHER_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:[₹$€£]|\b(?:rs|inr|usd|eur|gbp)\.?|\bending(?: in| with)?|\b(?:card|a/c|acct|account)(?: no\.?)?)\s*$",
    )
    .expect("the pattern is valid")
});
static UNICODE_DIGIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d$").expect("the pattern is valid"));

fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && UNICODE_DIGIT.is_match(c.encode_utf8(&mut [0; 4])))
}

fn joins_numbers(c: char) -> bool {
    matches!(c, '.' | ',' | ':' | '-')
}

fn number_goes_on(chars: &[char], end: usize) -> bool {
    match chars.get(end) {
        Some('/') => true,
        Some(&c) if joins_numbers(c) => chars.get(end + 1).is_some_and(|&next| is_digit(next)),
        Some(&c) => c.is_alphanumeric(),
        None => false,
    }
}

fn number_began_before(chars: &[char], start: usize) -> bool {
    let before = |back: usize| start.checked_sub(back).map(|at| chars[at]);
    match before(1) {
        Some('/') => true,
        Some(c) if joins_numbers(c) => before(2).is_some_and(is_digit),
        Some(c) => c.is_alphanumeric(),
        None => false,
    }
}

fn is_another_number(chars: &[char], start: usize) -> bool {
    let before: String = chars[start.saturating_sub(LOOK_BACK)..start]
        .iter()
        .collect();
    SAYS_IT_IS_ANOTHER_NUMBER.is_match(&before)
}

#[must_use]
fn blank_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        match after.find('>') {
            Some(end) if end > 0 => {
                out.push(' ');
                rest = &after[end + 1..];
            }
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[must_use]
pub(super) fn one_time_code(summary: &str, body: &str) -> Option<String> {
    let text = blank_tags(&format!("{summary} {body}"));
    if !SAYS_IT_IS_A_CODE.is_match(&text) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len())
        .filter(|&start| !number_began_before(&chars, start))
        .filter(|&start| !is_another_number(&chars, start))
        .find_map(|start| split_code_at(&chars, start).or_else(|| longest_code_at(&chars, start)))
}

fn split_code_at(chars: &[char], start: usize) -> Option<String> {
    let candidate = chars.get(start..start + SPLIT_LENGTH)?;
    let (first, rest) = candidate.split_at(SPLIT_HALF);
    let (separator, second) = rest.split_first()?;
    let is_code = first.iter().all(|&c| is_digit(c))
        && matches!(separator, ' ' | '-')
        && second.iter().all(|&c| is_digit(c))
        && !number_goes_on(chars, start + SPLIT_LENGTH);
    is_code.then(|| first.iter().chain(second).collect())
}

fn longest_code_at(chars: &[char], start: usize) -> Option<String> {
    let run = chars[start..]
        .iter()
        .take(LONGEST_RUN)
        .take_while(|&&c| is_digit(c))
        .count();
    (SHORTEST_RUN..=run)
        .rev()
        .find(|&length| !number_goes_on(chars, start + length))
        .map(|length| chars[start..start + length].iter().collect())
}

#[cfg(test)]
mod tests {
    use super::one_time_code;

    #[test]
    fn a_code_is_found_however_the_sentence_goes_on() {
        for (text, code) in [
            ("Your OTP is 123456. Do not share it.", "123456"),
            ("OTP: 123456, valid for 10 min", "123456"),
            ("Your code:123 456.", "123456"),
            ("G-482913 is your verification code", "482913"),
        ] {
            assert_eq!(one_time_code("", text).as_deref(), Some(code), "{text}");
        }
    }

    #[test]
    fn an_amount_or_a_card_is_no_code() {
        for text in [
            "OTP for txn of Rs 2500 at SHOP is 123456",
            "OTP for Rs.2500 on card ending 4321 is 123456.",
            "OTP for INR 4500.00 on card XX4321 is 123456",
            "Use OTP to pay ₹2500 from a/c 98765432: 123456",
        ] {
            assert_eq!(one_time_code("", text).as_deref(), Some("123456"), "{text}");
        }
        assert_eq!(one_time_code("", "Login to see your Rs 2500 refund"), None);
    }
}
