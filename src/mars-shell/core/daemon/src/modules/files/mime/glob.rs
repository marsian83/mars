#[must_use]
pub(in super::super) fn glob_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    matches_from(&pattern, &name)
}

fn matches_from(pattern: &[char], name: &[char]) -> bool {
    match pattern.first() {
        None => name.is_empty(),
        Some('*') => (0..=name.len()).any(|skip| matches_from(&pattern[1..], &name[skip..])),
        Some(&first) => {
            let Some((&letter, rest)) = name.split_first() else {
                return false;
            };
            let (fits, used) = match first {
                '?' => (true, 1),
                '[' => match class_end(pattern) {
                    Some(end) => (in_class(&pattern[1..end], letter), end + 1),
                    None => (letter == '[', 1),
                },
                _ => (letter == first, 1),
            };
            fits && matches_from(&pattern[used..], rest)
        }
    }
}

fn class_end(pattern: &[char]) -> Option<usize> {
    pattern
        .iter()
        .skip(2)
        .position(|&c| c == ']')
        .map(|at| at + 2)
}

fn in_class(class: &[char], letter: char) -> bool {
    let (negated, class) = match class.split_first() {
        Some(('!' | '^', rest)) => (true, rest),
        _ => (false, class),
    };
    let mut at = 0;
    let mut found = false;
    while at < class.len() {
        if at + 2 < class.len() && class[at + 1] == '-' {
            found |= (class[at]..=class[at + 2]).contains(&letter);
            at += 3;
        } else {
            found |= class[at] == letter;
            at += 1;
        }
    }
    found != negated
}
