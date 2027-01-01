mod num;
mod parse;
pub(crate) mod show;

use std::f64::consts;
use std::sync::LazyLock;

use num_bigint::BigInt;
use regex::Captures;
use regex::Regex;

use crate::modules::launcher::text;
use crate::util::py;
use num::Evaluated;
use num::Num;
use num::Raised;
use parse::Lit;
use parse::Node;
use parse::Op;

pub(super) const GLYPH: &str = "\u{F00EC}";
pub(super) const SCORE: f64 = 120.0;
const MAX_POWER: i64 = 10000;
const MAX_BITS: i64 = 1_000_000;

static PERCENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\d+(?:\.\d+)?)\s*%").expect("the percent pattern is a valid regex")
});
static PLUS_PERCENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\d+(?:\.\d+)?)\s*([-+])\s*(\d+(?:\.\d+)?)\s*%")
        .expect("the plus-percent pattern is a valid regex")
});
static MATHY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\d)]\s*[-+*/^%×÷]|\b(?:sqrt|cbrt|sin|cos|tan|asin|acos|atan|ln|log|log2|exp|abs|round|floor|ceil|fact)\s*\(|^\s*=")
        .expect("the arithmetic pattern is a valid regex")
});
static CONVERT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[^\w\s]?\s*[-+]?\d.*\s(to|in|as|into)\s+([^\d\s].*)$")
        .expect("the conversion pattern is a valid regex")
});
static TEMPERATURE_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d)\s*(°?[fck])$").expect("the temperature pattern is a valid regex")
});

const TEMPERATURE: [(&str, &str); 6] = [
    ("f", "°F"),
    ("c", "°C"),
    ("k", "K"),
    ("°f", "°F"),
    ("°c", "°C"),
    ("°k", "K"),
];
const LOWER_UNITS: [(&str, &str); 6] = [
    ("kb", "kB"),
    ("mb", "MB"),
    ("gb", "GB"),
    ("tb", "TB"),
    ("kmh", "km/h"),
    ("kph", "km/h"),
];
const QALC_PRODUCT_SIGNS: [char; 2] = ['×', '·'];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Answer {
    pub show: String,
    pub plain: String,
}

#[must_use]
pub(super) fn answer(text: &str) -> Option<Answer> {
    if !MATHY.is_match(text) {
        return None;
    }
    let value = evaluate(text)?;
    match &value {
        Num::Complex(..) => None,
        Num::Float(f) if !f.is_finite() => None,
        _ => {
            let (show, plain) = show::shown(&value);
            Some(Answer { show, plain })
        }
    }
}

#[must_use]
pub(super) fn typed_expression(text: &str) -> &str {
    py::strip(py::strip(text).trim_start_matches('='))
}

fn evaluate(text: &str) -> Option<Num> {
    let expression = typed_expression(text)
        .replace('^', "**")
        .replace('×', "*")
        .replace('÷', "/");
    let expression = PLUS_PERCENT.replace_all(&expression, "($1 * (1 $2 $3/100))");
    let expression = PERCENT
        .replace_all(&expression, "($1/100)")
        .replace(" of ", " * ");
    walk(&parse::parse(&expression)?).ok()
}

fn walk(node: &Node) -> Evaluated {
    match node {
        Node::Lit(Lit::Int(i)) => Ok(Num::Int(i.clone())),
        Node::Lit(Lit::Float(f)) => Ok(Num::Float(*f)),
        Node::Lit(Lit::Bool(b)) => Ok(Num::Bool(*b)),
        Node::Name(name) => constant(name),
        Node::Neg(x) => Ok(num::neg(walk(x)?)),
        Node::Pos(x) => Ok(num::pos(walk(x)?)),
        Node::Bin(op, left, right) => binary(*op, &walk(left)?, &walk(right)?),
        Node::Call(name, args) => call(name, args),
    }
}

fn constant(name: &str) -> Evaluated {
    match name {
        "pi" | "π" => Ok(Num::Float(consts::PI)),
        "e" => Ok(Num::Float(consts::E)),
        "tau" => Ok(Num::Float(consts::TAU)),
        _ => Err(Raised),
    }
}

fn binary(op: Op, left: &Num, right: &Num) -> Evaluated {
    match op {
        Op::Add => num::add(left, right),
        Op::Sub => num::sub(left, right),
        Op::Mul => num::mul(left, right),
        Op::Div => num::div(left, right),
        Op::FloorDiv => num::floordiv(left, right),
        Op::Mod => num::rem(left, right),
        Op::Pow => guarded_power(left, right),
    }
}

fn guarded_power(base: &Num, exponent: &Num) -> Evaluated {
    if num::abs_exceeds(exponent, MAX_POWER)? {
        return Err(Raised);
    }
    if let (Some(base), Some(exponent)) = (base.int(), exponent.int()) {
        let bits = BigInt::from(base.bits()) * exponent;
        if bits > BigInt::from(MAX_BITS) {
            return Err(Raised);
        }
    }
    num::pow(base, exponent)
}

fn call(name: &str, args: &[Node]) -> Evaluated {
    let values: Vec<Num> = args.iter().map(walk).collect::<Result<_, _>>()?;
    let only = || match values.as_slice() {
        [value] => Ok(value),
        _ => Err(Raised),
    };
    match name {
        "sqrt" => num::math1(only()?, f64::sqrt),
        "cbrt" => cube_root(only()?),
        "sin" => num::math1(only()?, f64::sin),
        "cos" => num::math1(only()?, f64::cos),
        "tan" => num::math1(only()?, f64::tan),
        "asin" => num::math1(only()?, f64::asin),
        "acos" => num::math1(only()?, f64::acos),
        "atan" => num::math1(only()?, f64::atan),
        "ln" => natural_log(&values),
        "log" => num::log_of(only()?, f64::log10, 2f64.log10()).map(Num::Float),
        "log2" => num::log_of(only()?, f64::log2, 1.0).map(Num::Float),
        "exp" => num::math1(only()?, f64::exp),
        "abs" => num::abs(only()?),
        "round" => match values.as_slice() {
            [value] => num::round(value, None),
            [value, digits] => num::round(value, Some(digits)),
            _ => Err(Raised),
        },
        "floor" => num::floor_ceil(only()?, num::Toward::Floor),
        "ceil" => num::floor_ceil(only()?, num::Toward::Ceiling),
        "fact" => num::fact(only()?),
        _ => Err(Raised),
    }
}

fn cube_root(x: &Num) -> Evaluated {
    let root = num::pow(&num::abs(x)?, &Num::Float(1.0 / 3.0))?;
    Ok(Num::Float(root.float()?.copysign(x.float()?)))
}

fn natural_log(values: &[Num]) -> Evaluated {
    let ln = |x: &Num| num::log_of(x, f64::ln, 2f64.ln());
    match values {
        [x] => ln(x).map(Num::Float),
        [x, base] => {
            let (numerator, denominator) = (ln(x)?, ln(base)?);
            if denominator == 0.0 {
                return Err(Raised);
            }
            Ok(Num::Float(numerator / denominator))
        }
        _ => Err(Raised),
    }
}

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phrasing {
    Conversion,
    Other,
}

#[must_use]
pub(super) fn phrasing(text: &str) -> Phrasing {
    if CONVERT.is_match(text) {
        Phrasing::Conversion
    } else {
        Phrasing::Other
    }
}

#[must_use]
pub(super) fn wants_qalc(text: &str) -> bool {
    CONVERT.is_match(text) && evaluate(text).is_none()
}

#[must_use]
pub(super) fn qalc_query(text: &str) -> Option<String> {
    let text = py::strip(text);
    let parts = CONVERT.captures(text)?;
    let mut head = text[..parts.get(1)?.start()]
        .trim_end_matches(py::space)
        .to_string();
    let mut target = py::strip(parts.get(2)?.as_str()).to_string();
    if let Some(temperature) = lookup(&TEMPERATURE, &text::lower(&target)) {
        target = temperature.into();
        head = TEMPERATURE_END
            .replace(&head, |c: &Captures| {
                let unit = lookup(&TEMPERATURE, &text::lower(&c[2])).unwrap_or("");
                format!("{} {unit}", &c[1])
            })
            .into_owned();
    }
    let head = qalc_units(&head);
    let target = qalc_units(&target);
    let only_that_unit = if target.starts_with(['+', '-']) {
        ""
    } else {
        "-"
    };
    Some(format!("{head} to {only_that_unit}{target}"))
}

fn qalc_units(words: &str) -> String {
    let words: Vec<&str> = text::split(words)
        .into_iter()
        .map(|word| lookup(&LOWER_UNITS, &text::lower(word)).unwrap_or(word))
        .collect();
    words.join(" ")
}

#[must_use]
pub(super) fn qalc_answer(text: &str, line: &str) -> Option<Answer> {
    let line = py::strip(line);
    let lowered_line = text::lower(line);
    if line.is_empty()
        || lowered_line.contains("error")
        || lowered_line == text::lower(py::strip(text))
    {
        return None;
    }
    let value = py::strip(line.trim_start_matches(['=', '≈', ' '])).to_string();
    let product_not_asked = QALC_PRODUCT_SIGNS
        .iter()
        .any(|sign| value.contains(*sign) && !text.contains(*sign));
    if product_not_asked {
        return None;
    }
    Some(Answer {
        show: value.clone(),
        plain: value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown_answer(text: &str) -> Option<String> {
        answer(text).map(|a| a.show)
    }

    #[test]
    fn sums_as_python_works_them_out() {
        assert_eq!(shown_answer("2^10").as_deref(), Some("1,024"));
        assert_eq!(shown_answer("-2**2").as_deref(), Some("-4"));
        assert_eq!(shown_answer("2**3**2").as_deref(), Some("512"));
        assert_eq!(shown_answer("15% of 80").as_deref(), Some("12"));
        assert_eq!(shown_answer("100 + 10%").as_deref(), Some("110"));
        assert_eq!(shown_answer("1/3").as_deref(), Some("0.3333333333"));
        assert_eq!(shown_answer("7 // -2").as_deref(), Some("-4"));
        assert_eq!(shown_answer("(-7) % 3").as_deref(), Some("2"));
        assert_eq!(
            shown_answer("-7 % 3"),
            None,
            "% after a digit is a percent: \"-(7/100) 3\" isn't a sum"
        );
        assert_eq!(shown_answer("2**10001"), None, "the power guard");
        assert_eq!(shown_answer("1/0"), None);
        assert_eq!(shown_answer("5"), None, "a lone number isn't a sum");
        assert_eq!(shown_answer("abs((-8)**(1/3))").as_deref(), Some("2"));
    }

    #[test]
    fn rounding_far_past_the_first_digit_is_zero_at_once() {
        assert_eq!(shown_answer("round(5, -999999999)").as_deref(), Some("0"));
        assert_eq!(shown_answer("round(-7, -2)").as_deref(), Some("0"));
        assert_eq!(shown_answer("round(5, -1)").as_deref(), Some("0"));
        assert_eq!(shown_answer("round(7, -1)").as_deref(), Some("10"));
        assert_eq!(shown_answer("round(15, -1)").as_deref(), Some("20"));
        assert_eq!(shown_answer("round(64, -2)").as_deref(), Some("100"));
    }

    #[test]
    fn kelvin_with_a_degree_sign_is_still_kelvin() {
        assert_eq!(qalc_query("300 °K to C"), qalc_query("300 K to C"));
        assert_eq!(qalc_query("300 °K to C").as_deref(), Some("300 K to -°C"));
        assert_eq!(qalc_query("27 C to °K").as_deref(), Some("27 °C to -K"));
    }
}
