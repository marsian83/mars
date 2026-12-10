use std::fmt::Write as _;

use serde_json::Value;

#[must_use]
pub fn space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub fn strip(s: &str) -> &str {
    s.trim_matches(space)
}

pub fn split(s: &str) -> Vec<&str> {
    s.split(space).filter(|w| !w.is_empty()).collect()
}

#[must_use]
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if matches!(
            c,
            '\n' | '\r'
                | '\u{0b}'
                | '\u{0c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        ) {
            out.push(&s[start..at]);
            let mut end = at + c.len_utf8();
            if c == '\r'
                && let Some(&(newline, '\n')) = chars.peek()
            {
                chars.next();
                end = newline + 1;
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn digits_ok(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('_')
        && !s.ends_with('_')
        && !s.contains("__")
        && s.chars().all(|c| c.is_ascii_digit() || c == '_')
}

#[must_use]
pub fn int(s: &str) -> Option<i64> {
    let t = strip(s);
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    if !digits_ok(body) {
        return None;
    }
    let digits: String = body.chars().filter(|c| *c != '_').collect();
    let v: i64 = digits.parse().ok()?;
    Some(if neg { -v } else { v })
}

pub fn float(s: &str) -> Option<f64> {
    let t = strip(s);
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let lower = body.to_ascii_lowercase();
    let v = match lower.as_str() {
        "inf" | "infinity" => f64::INFINITY,
        "nan" => f64::NAN,
        _ => {
            let (mant, exp) = match lower.split_once('e') {
                Some((m, e)) => (m, Some(e)),
                None => (lower.as_str(), None),
            };
            let (int_part, frac) = match mant.split_once('.') {
                Some((i, f)) => (i, Some(f)),
                None => (mant, None),
            };
            let ok_group = |g: &str| g.is_empty() || digits_ok(g);
            if !ok_group(int_part)
                || !frac.is_none_or(ok_group)
                || (int_part.is_empty() && frac.is_none_or(str::is_empty))
            {
                return None;
            }
            if let Some(e) = exp {
                let e = e.strip_prefix(['+', '-']).unwrap_or(e);
                if !digits_ok(e) {
                    return None;
                }
            }
            lower.replace('_', "").parse::<f64>().ok()?
        }
    };
    Some(if neg { -v } else { v })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Python's round gives an int; the floats rounded here are far inside i64"
)]
#[must_use]
pub fn round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

#[must_use]
pub fn floordiv(a: i64, b: i64) -> i64 {
    a.div_euclid(b) - i64::from(b < 0 && a.rem_euclid(b) != 0)
}

#[must_use]
pub fn modulo(a: i64, b: i64) -> i64 {
    a - b * floordiv(a, b)
}

#[must_use]
pub fn g(x: f64) -> String {
    g_to_digits(x, G_DIGITS)
}

#[must_use]
pub fn g_to_digits(x: f64, precision: usize) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let scientific = format!("{:.*e}", precision - 1, x);
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("Rust's {:e} format always writes an exponent");
    let exponent: i64 = exponent
        .parse()
        .expect("Rust's {:e} exponent is a decimal int");
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let fixed_below = i64::try_from(precision).unwrap_or(i64::MAX);
    if (SMALLEST_PLAIN_EXPONENT..fixed_below).contains(&exponent) {
        return format!("{sign}{}", fixed_notation(&digits, exponent));
    }
    let (first, rest) = digits.split_at(1);
    let rest = rest.trim_end_matches('0');
    let mantissa = if rest.is_empty() {
        first.to_string()
    } else {
        format!("{first}.{rest}")
    };
    let exponent_sign = if exponent < 0 { '-' } else { '+' };
    format!("{sign}{mantissa}e{exponent_sign}{:02}", exponent.abs())
}

fn fixed_notation(digits: &str, exponent: i64) -> String {
    let text = if let Ok(whole_digits_less_one) = usize::try_from(exponent) {
        let whole_digits = whole_digits_less_one + 1;
        let (whole, fraction) = digits.split_at(whole_digits.min(digits.len()));
        let padding = "0".repeat(whole_digits.saturating_sub(digits.len()));
        format!("{whole}{padding}.{fraction}")
    } else {
        let leading_zeros =
            usize::try_from(exponent.unsigned_abs() - 1).expect("a plain exponent is at least -4");
        format!("0.{}{digits}", "0".repeat(leading_zeros))
    };
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

#[must_use]
pub fn pct0(x: f64) -> String {
    format!("{:.0}%", x * 100.0)
}

pub fn sum(xs: impl IntoIterator<Item = f64>) -> f64 {
    let (mut total, mut compensation) = (0.0_f64, 0.0_f64);
    for x in xs {
        let next = total + x;
        compensation += if total.abs() >= x.abs() {
            (total - next) + x
        } else {
            (x - next) + total
        };
        total = next;
    }
    if compensation != 0.0 && compensation.is_finite() {
        total + compensation
    } else {
        total
    }
}

const SMALLEST_PLAIN_FLOAT: f64 = 1e-4;
const LARGEST_PLAIN_FLOAT: f64 = 1e16;
const G_DIGITS: usize = 6;
const SMALLEST_PLAIN_EXPONENT: i64 = -4;

#[must_use]
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

#[must_use]
pub fn truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(truthy)
}

#[must_use]
pub fn number(v: Option<&Value>, default: f64) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        _ => default,
    }
}

#[must_use]
pub fn flag(v: Option<&Value>, default: bool) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => default,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Python's int() of a float: toward zero, saturating past the range"
)]
#[must_use]
pub fn int_of(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.trunc() as i64))
            .unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

#[must_use]
pub fn stringify(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (_, Some(u), _) => u.to_string(),
            (_, _, Some(f)) => float_text(f),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

fn float_text(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let magnitude = f.abs();
    if magnitude != 0.0 && !(SMALLEST_PLAIN_FLOAT..LARGEST_PLAIN_FLOAT).contains(&magnitude) {
        let scientific = format!("{f:e}");
        let (mantissa, exponent) = scientific
            .split_once('e')
            .expect("`{:e}` always writes an exponent");
        let exponent: i32 = exponent.parse().expect("`{:e}` writes a whole exponent");
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }
    if f.fract() == 0.0 {
        format!("{f:.1}")
    } else {
        format!("{f}")
    }
}

#[must_use]
pub fn upper_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[must_use]
pub fn dumps<T: serde::Serialize>(value: &T, indent: &[u8]) -> String {
    let mut pretty = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent);
    let mut writer = serde_json::Serializer::with_formatter(&mut pretty, formatter);
    value
        .serialize(&mut writer)
        .expect("JSON values and maps always serialize");
    let mut out = String::with_capacity(pretty.len());
    for c in String::from_utf8_lossy(&pretty).chars() {
        if c.is_ascii() {
            out.push(c);
            continue;
        }
        let mut units = [0u16; 2];
        for unit in c.encode_utf16(&mut units) {
            write!(out, "\\u{unit:04x}").expect("writing to a String can't fail");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g_is_pythons() {
        assert_eq!(g_to_digits(1.0 / 3.0, 10), "0.3333333333");
        assert_eq!(g_to_digits(1e16, 10), "1e+16");
        assert_eq!(g_to_digits(123_456_789_012.5, 10), "1.23456789e+11");
        assert_eq!(g_to_digits(0.000_123_4, 10), "0.0001234");
        assert_eq!(g_to_digits(0.000_012_34, 10), "1.234e-05");
        assert_eq!(g_to_digits(9.999_999_999_95, 10), "10");
    }

    #[test]
    fn splitlines_is_pythons() {
        assert_eq!(
            splitlines("a\r\nb\rc\x0bd\x1ce\u{2028}f\n"),
            ["a", "b", "c", "d", "e", "f"]
        );
        assert_eq!(splitlines(""), Vec::<&str>::new());
        assert_eq!(splitlines("\n\n"), ["", ""]);
        assert_eq!(splitlines("x"), ["x"]);
    }

    #[test]
    fn int_and_float_take_what_python_takes() {
        assert_eq!(int(" 1_000\n"), Some(1000));
        assert_eq!(int("+7"), Some(7));
        assert_eq!(int("-0"), Some(0));
        for bad in ["", "1__0", "_1", "1_", "1.0", "0x1", "- 1", "١"] {
            assert_eq!(int(bad), None, "{bad:?}");
        }
        assert_eq!(float("1e3"), Some(1000.0));
        assert_eq!(float(" -Infinity "), Some(f64::NEG_INFINITY));
        assert!(float("nan").unwrap().is_nan());
        assert_eq!(float("1_0.5"), Some(10.5));
        assert_eq!(float(".5"), Some(0.5));
        assert_eq!(float("5."), Some(5.0));
        for bad in ["", ".", "e5", "1e", "1_.5", "inf_", "0x10", "1e_5"] {
            assert_eq!(float(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn floor_division() {
        assert_eq!((floordiv(-7, 60), modulo(-7, 60)), (-1, 53));
        assert_eq!((floordiv(125, 60), modulo(125, 60)), (2, 5));
    }

    #[test]
    fn fixed_point_rounds_like_python() {
        assert_eq!(format!("{:.1}", 0.25), "0.2");
        assert_eq!(format!("{:.0}", 2.5), "2");
        assert_eq!(format!("{:.2}", 2.675), "2.67");
        assert_eq!(pct0(0.995), "100%");
        assert_eq!(pct0(0.125), "12%");
        assert_eq!(round(2.5), 2);
        assert_eq!(round(-0.5), 0);
    }
}
