use std::collections::HashMap;
use std::sync::OnceLock;

const DATA: &str = include_str!("unicode.tsv");
const HANGUL_FIRST: u32 = 0xac00;
const HANGUL_LAST: u32 = 0xd7a3;
const HANGUL_LEADING: u32 = 0x1100;
const HANGUL_VOWEL: u32 = 0x1161;
const HANGUL_TRAILING_BEFORE: u32 = 0x11a7;
const HANGUL_VOWELS_TIMES_TRAILING: u32 = 588;
const HANGUL_TRAILING: u32 = 28;

struct Range {
    first: u32,
    last: u32,
}

struct Tables {
    alnum: Vec<Range>,
    fold: HashMap<char, String>,
    nfkd: HashMap<char, String>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Tables {
            alnum: Vec::new(),
            fold: HashMap::new(),
            nfkd: HashMap::new(),
        };
        let hex = |s: &str| u32::from_str_radix(s, 16).unwrap_or(0);
        let seq = |s: &str| {
            s.split(' ')
                .filter_map(|x| char::from_u32(hex(x)))
                .collect::<String>()
        };
        for line in DATA.lines().filter(|l| !l.starts_with('#')) {
            let mut f = line.split('\t');
            match (f.next(), f.next(), f.next()) {
                (Some("A"), Some(first), Some(last)) => t.alnum.push(Range {
                    first: hex(first),
                    last: hex(last),
                }),
                (Some("F"), Some(c), Some(s)) => {
                    if let Some(c) = char::from_u32(hex(c)) {
                        t.fold.insert(c, seq(s));
                    }
                }
                (Some("D"), Some(c), Some(s)) => {
                    if let Some(c) = char::from_u32(hex(c)) {
                        t.nfkd.insert(c, seq(s));
                    }
                }
                _ => {}
            }
        }
        t
    })
}

#[must_use]
pub fn alnum(c: char) -> bool {
    let point = u32::from(c);
    let ranges = &tables().alnum;
    let i = ranges.partition_point(|r| r.last < point);
    ranges.get(i).is_some_and(|r| r.first <= point)
}

#[must_use]
pub fn casefold(s: &str) -> String {
    let t = tables();
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match t.fold.get(&c) {
            Some(f) => out.push_str(f),
            None => out.push(c),
        }
    }
    out
}

#[must_use]
pub(super) fn nfkd(s: &str) -> String {
    let t = tables();
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let point = u32::from(c);
        if (HANGUL_FIRST..=HANGUL_LAST).contains(&point) {
            out.push_str(&hangul_jamo(point - HANGUL_FIRST));
        } else if let Some(d) = t.nfkd.get(&c) {
            out.push_str(d);
        } else {
            out.push(c);
        }
    }
    out
}

fn hangul_jamo(syllable: u32) -> String {
    let leading = HANGUL_LEADING + syllable / HANGUL_VOWELS_TIMES_TRAILING;
    let vowel = HANGUL_VOWEL + (syllable % HANGUL_VOWELS_TIMES_TRAILING) / HANGUL_TRAILING;
    let trailing = HANGUL_TRAILING_BEFORE + syllable % HANGUL_TRAILING;
    let mut jamo: String = [leading, vowel]
        .into_iter()
        .filter_map(char::from_u32)
        .collect();
    if trailing != HANGUL_TRAILING_BEFORE {
        jamo.extend(char::from_u32(trailing));
    }
    jamo
}

#[must_use]
pub(super) fn space(c: char) -> bool {
    crate::util::py::space(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pythons_rules_not_rusts() {
        assert!(alnum('a') && alnum('٣') && alnum('क') && alnum('²'));
        assert!(
            !alnum('ा'),
            "a Devanagari vowel sign: alphabetic in Rust, not alnum in Python"
        );
        assert!(!alnum('_') && !alnum(' '));
        assert_eq!(casefold("Straße ΣΑΣ"), "strasse σασ");
        assert_eq!(nfkd("é"), "e\u{301}");
        assert_eq!(nfkd("ﬁ"), "fi");
        assert_eq!(nfkd("한"), "\u{1112}\u{1161}\u{11AB}");
    }
}
