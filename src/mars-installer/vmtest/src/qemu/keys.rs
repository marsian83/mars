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

fn plain(key: &'static str) -> Chord {
    Chord {
        key,
        modifier: Modifier::None,
    }
}

fn shifted(key: &'static str) -> Chord {
    Chord {
        key,
        modifier: Modifier::Shift,
    }
}

fn alt_gr(key: &'static str) -> Chord {
    Chord {
        key,
        modifier: Modifier::AltGr,
    }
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
        Some(shifted(key))
    } else {
        Some(plain(key))
    }
}

fn us(character: char) -> Option<Chord> {
    if let Some(chord) = letter(character, &[]) {
        return Some(chord);
    }
    if let Some(key) = digit_key(character) {
        return Some(plain(key));
    }
    match character {
        ' ' => Some(plain("spc")),
        '-' => Some(plain("minus")),
        '=' => Some(plain("equal")),
        '[' => Some(plain("bracket_left")),
        ']' => Some(plain("bracket_right")),
        '\\' => Some(plain("backslash")),
        ';' => Some(plain("semicolon")),
        '\'' => Some(plain("apostrophe")),
        '`' => Some(plain("grave_accent")),
        ',' => Some(plain("comma")),
        '.' => Some(plain("dot")),
        '/' => Some(plain("slash")),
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
    Some(shifted(key))
}

fn de(character: char) -> Option<Chord> {
    if let Some(chord) = letter(character, &[('y', 'z'), ('z', 'y')]) {
        return Some(chord);
    }
    if let Some(key) = digit_key(character) {
        return Some(plain(key));
    }
    match character {
        ' ' => Some(plain("spc")),
        'ä' => Some(plain("apostrophe")),
        'ö' => Some(plain("semicolon")),
        'ü' => Some(plain("bracket_left")),
        'Ä' => Some(shifted("apostrophe")),
        'Ö' => Some(shifted("semicolon")),
        'Ü' => Some(shifted("bracket_left")),
        'ß' => Some(plain("minus")),
        '-' => Some(plain("slash")),
        '_' => Some(shifted("slash")),
        '.' => Some(plain("dot")),
        ':' => Some(shifted("dot")),
        ',' => Some(plain("comma")),
        ';' => Some(shifted("comma")),
        '+' => Some(plain("bracket_right")),
        '*' => Some(shifted("bracket_right")),
        '#' => Some(plain("backslash")),
        '\'' => Some(shifted("backslash")),
        '<' => Some(plain("less")),
        '>' => Some(shifted("less")),
        '!' => Some(shifted("1")),
        '"' => Some(shifted("2")),
        '§' => Some(shifted("3")),
        '$' => Some(shifted("4")),
        '%' => Some(shifted("5")),
        '&' => Some(shifted("6")),
        '/' => Some(shifted("7")),
        '(' => Some(shifted("8")),
        ')' => Some(shifted("9")),
        '=' => Some(shifted("0")),
        '?' => Some(shifted("minus")),
        '@' => Some(alt_gr("q")),
        '€' => Some(alt_gr("e")),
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
        return Some(shifted(key));
    }
    match character {
        ' ' => Some(plain("spc")),
        '&' => Some(plain("1")),
        'é' => Some(plain("2")),
        '"' => Some(plain("3")),
        '\'' => Some(plain("4")),
        '(' => Some(plain("5")),
        '-' => Some(plain("6")),
        'è' => Some(plain("7")),
        '_' => Some(plain("8")),
        'ç' => Some(plain("9")),
        'à' => Some(plain("0")),
        ')' => Some(plain("minus")),
        '=' => Some(plain("equal")),
        '+' => Some(shifted("equal")),
        ',' => Some(plain("m")),
        '?' => Some(shifted("m")),
        ';' => Some(plain("comma")),
        '.' => Some(shifted("comma")),
        ':' => Some(plain("dot")),
        '/' => Some(shifted("dot")),
        '!' => Some(plain("slash")),
        'ù' => Some(plain("apostrophe")),
        '*' => Some(plain("backslash")),
        '<' => Some(plain("less")),
        '>' => Some(shifted("less")),
        '@' => Some(alt_gr("0")),
        '€' => Some(alt_gr("e")),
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
