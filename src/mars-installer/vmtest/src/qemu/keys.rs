use anyhow::Context;

const LETTERS: [&str; 26] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z",
];
const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
const SHIFT: &str = "shift";
const ALT_GR: &str = "alt_r";
pub(crate) const ENTER: &str = "ret";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    Us,
    De,
    Fr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modifier {
    None,
    Shift,
    AltGr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Chord {
    key: &'static str,
    modifier: Modifier,
}

pub(crate) fn chords(text: &str, layout: &str) -> anyhow::Result<Vec<Vec<&'static str>>> {
    let layout = match layout {
        "us" | "ru" => Layout::Us,
        "de" => Layout::De,
        "fr" => Layout::Fr,
        other => anyhow::bail!("no key table for the {other} layout"),
    };
    text.chars()
        .map(|character| {
            let chord = chord(layout, character).with_context(|| {
                format!("the {layout:?} key table has no key for {character:?}")
            })?;
            Ok(match chord.modifier {
                Modifier::None => vec![chord.key],
                Modifier::Shift => vec![SHIFT, chord.key],
                Modifier::AltGr => vec![ALT_GR, chord.key],
            })
        })
        .collect()
}

fn chord(layout: Layout, character: char) -> Option<Chord> {
    match layout {
        Layout::Us => us(character),
        Layout::De => de(character),
        Layout::Fr => fr(character),
    }
}

fn plain(key: &'static str) -> Option<Chord> {
    Some(Chord {
        key,
        modifier: Modifier::None,
    })
}

fn shifted(key: &'static str) -> Option<Chord> {
    Some(Chord {
        key,
        modifier: Modifier::Shift,
    })
}

fn alt_gr(key: &'static str) -> Option<Chord> {
    Some(Chord {
        key,
        modifier: Modifier::AltGr,
    })
}

fn letter_key(lower: char) -> Option<&'static str> {
    let index = u32::from(lower).checked_sub(u32::from('a'))?;
    LETTERS.get(usize::try_from(index).ok()?).copied()
}

fn digit_key(character: char) -> Option<&'static str> {
    let digit = character.to_digit(10)?;
    DIGITS.get(usize::try_from(digit).ok()?).copied()
}

fn letter(character: char, swaps: &[(char, char)]) -> Option<Chord> {
    if !character.is_ascii_alphabetic() {
        return None;
    }
    let lower = character.to_ascii_lowercase();
    let position = swaps
        .iter()
        .find_map(|&(typed, at)| (typed == lower).then_some(at))
        .unwrap_or(lower);
    let key = letter_key(position)?;
    if character.is_ascii_uppercase() {
        shifted(key)
    } else {
        plain(key)
    }
}

fn us(character: char) -> Option<Chord> {
    if let Some(chord) = letter(character, &[]) {
        return Some(chord);
    }
    if let Some(key) = digit_key(character) {
        return plain(key);
    }
    match character {
        ' ' => plain("spc"),
        '-' => plain("minus"),
        '=' => plain("equal"),
        '[' => plain("bracket_left"),
        ']' => plain("bracket_right"),
        '\\' => plain("backslash"),
        ';' => plain("semicolon"),
        '\'' => plain("apostrophe"),
        '`' => plain("grave_accent"),
        ',' => plain("comma"),
        '.' => plain("dot"),
        '/' => plain("slash"),
        _ => us_shifted(character),
    }
}

fn us_shifted(character: char) -> Option<Chord> {
    let key = match character {
        '!' => "1",
        '@' => "2",
        '#' => "3",
        '$' => "4",
        '%' => "5",
        '^' => "6",
        '&' => "7",
        '*' => "8",
        '(' => "9",
        ')' => "0",
        '_' => "minus",
        '+' => "equal",
        '{' => "bracket_left",
        '}' => "bracket_right",
        '|' => "backslash",
        ':' => "semicolon",
        '"' => "apostrophe",
        '~' => "grave_accent",
        '<' => "comma",
        '>' => "dot",
        '?' => "slash",
        _ => return None,
    };
    shifted(key)
}

fn de(character: char) -> Option<Chord> {
    if let Some(chord) = letter(character, &[('y', 'z'), ('z', 'y')]) {
        return Some(chord);
    }
    if let Some(key) = digit_key(character) {
        return plain(key);
    }
    match character {
        ' ' => plain("spc"),
        'ä' => plain("apostrophe"),
        'ö' => plain("semicolon"),
        'ü' => plain("bracket_left"),
        'Ä' => shifted("apostrophe"),
        'Ö' => shifted("semicolon"),
        'Ü' => shifted("bracket_left"),
        'ß' => plain("minus"),
        '-' => plain("slash"),
        '_' => shifted("slash"),
        '.' => plain("dot"),
        ':' => shifted("dot"),
        ',' => plain("comma"),
        ';' => shifted("comma"),
        '+' => plain("bracket_right"),
        '*' => shifted("bracket_right"),
        '#' => plain("backslash"),
        '\'' => shifted("backslash"),
        '<' => plain("less"),
        '>' => shifted("less"),
        '!' => shifted("1"),
        '"' => shifted("2"),
        '§' => shifted("3"),
        '$' => shifted("4"),
        '%' => shifted("5"),
        '&' => shifted("6"),
        '/' => shifted("7"),
        '(' => shifted("8"),
        ')' => shifted("9"),
        '=' => shifted("0"),
        '?' => shifted("minus"),
        '@' => alt_gr("q"),
        '€' => alt_gr("e"),
        _ => None,
    }
}

fn fr(character: char) -> Option<Chord> {
    if let Some(chord) = letter(character, &[('a', 'q'), ('q', 'a'), ('z', 'w'), ('w', 'z')]) {
        return Some(match character.to_ascii_lowercase() {
            'm' => Chord {
                key: "semicolon",
                ..chord
            },
            _ => chord,
        });
    }
    if let Some(key) = digit_key(character) {
        return shifted(key);
    }
    match character {
        ' ' => plain("spc"),
        '&' => plain("1"),
        'é' => plain("2"),
        '"' => plain("3"),
        '\'' => plain("4"),
        '(' => plain("5"),
        '-' => plain("6"),
        'è' => plain("7"),
        '_' => plain("8"),
        'ç' => plain("9"),
        'à' => plain("0"),
        ')' => plain("minus"),
        '=' => plain("equal"),
        '+' => shifted("equal"),
        ',' => plain("m"),
        '?' => shifted("m"),
        ';' => plain("comma"),
        '.' => shifted("comma"),
        ':' => plain("dot"),
        '/' => shifted("dot"),
        '!' => plain("slash"),
        'ù' => plain("apostrophe"),
        '*' => plain("backslash"),
        '<' => plain("less"),
        '>' => shifted("less"),
        '@' => alt_gr("0"),
        '€' => alt_gr("e"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_german_passphrase_is_typed_where_a_german_keyboard_has_it() {
        let typed = chords("yZä@ß", "de").unwrap();
        assert_eq!(
            typed,
            vec![
                vec!["z"],
                vec![SHIFT, "y"],
                vec!["apostrophe"],
                vec![ALT_GR, "q"],
                vec!["minus"],
            ]
        );
    }

    #[test]
    fn a_french_keyboard_needs_shift_for_digits_and_moves_letters() {
        assert_eq!(
            chords("a1m", "fr").unwrap(),
            vec![vec!["q"], vec![SHIFT, "1"], vec!["semicolon"]]
        );
    }

    #[test]
    fn a_character_without_a_key_is_an_error_not_a_guess() {
        assert!(chords("ä", "us").is_err());
        assert!(chords("a", "jp").is_err());
    }
}
