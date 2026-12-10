use num_bigint::BigInt;
use num_traits::Signed;

use super::num::Num;
use super::num::f64_to_int;
use super::num::log_of;
use crate::util::py::g_to_digits;

const DIGITS_MAX_BITS: u64 = 13_280;
const MAX_EXACT_FLOAT_INT: f64 = 1e15;
const MAX_GROUPED_CHARS: usize = 30;
const SHOWN_FLOAT_DIGITS: usize = 10;

#[must_use]
pub(super) fn shown(value: &Num) -> (String, String) {
    match value {
        Num::Bool(b) => (
            u8::from(*b).to_string(),
            if *b { "True" } else { "False" }.into(),
        ),
        Num::Float(f) if f.fract() == 0.0 && f.abs() < MAX_EXACT_FLOAT_INT => {
            shown(&Num::Int(f64_to_int(*f)))
        }
        Num::Float(f) => {
            let plain = g_to_digits(*f, SHOWN_FLOAT_DIGITS);
            let show = if plain.contains('e') {
                plain.clone()
            } else {
                group(&plain)
            };
            (show, plain)
        }
        Num::Int(i) => {
            if i.bits() > DIGITS_MAX_BITS {
                let plain = scientific(i);
                return (plain.clone(), plain);
            }
            let plain = i.to_string();
            let show = if plain.chars().count() <= MAX_GROUPED_CHARS {
                group(&plain)
            } else {
                plain.clone()
            };
            (show, plain)
        }
        Num::Complex(..) => (String::new(), String::new()),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the floor of a decimal exponent of an int in memory fits i64"
)]
fn scientific(i: &BigInt) -> String {
    let log = log_of(&Num::Int(i.abs()), f64::log10, 2f64.log10()).unwrap_or(0.0);
    let exponent = log.floor();
    let mantissa = 10f64.powf(log - exponent);
    let sign = if i.is_negative() { "-" } else { "" };
    format!(
        "{sign}{}e{}",
        g_to_digits(mantissa, SHOWN_FLOAT_DIGITS),
        exponent as i64
    )
}

#[must_use]
fn group(s: &str) -> String {
    let (sign, rest) = s.strip_prefix('-').map_or(("", s), |r| ("-", r));
    let (int, frac) = rest
        .split_once('.')
        .map_or((rest, None), |(i, f)| (i, Some(f)));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    match frac {
        Some(f) => format!("{sign}{out}.{f}"),
        None => format!("{sign}{out}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_grouped_in_threes() {
        assert_eq!(group("-1234567.891"), "-1,234,567.891");
    }
}
