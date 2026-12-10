use std::iter::Peekable;
use std::str::Chars;

const ESCAPABLE_IN_DOUBLE_QUOTES: [char; 5] = ['"', '\\', '$', '`', '\n'];

fn single_quoted(chars: &mut Peekable<Chars<'_>>, word: &mut String) -> Option<()> {
    loop {
        match chars.next()? {
            '\'' => return Some(()),
            c => word.push(c),
        }
    }
}

fn double_quoted(chars: &mut Peekable<Chars<'_>>, word: &mut String) -> Option<()> {
    loop {
        match chars.next()? {
            '"' => return Some(()),
            '\\' => match chars.next()? {
                '\n' => {}
                c if ESCAPABLE_IN_DOUBLE_QUOTES.contains(&c) => word.push(c),
                c => {
                    word.push('\\');
                    word.push(c);
                }
            },
            c => word.push(c),
        }
    }
}

fn skip_comment(chars: &mut Peekable<Chars<'_>>) {
    while chars.next_if(|c| *c != '\n').is_some() {}
}

#[must_use]
pub fn shell_argv(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars().peekable();
    let mut after_blank = true;
    while let Some(c) = chars.next() {
        let starts_comment = c == '#' && word.is_none() && after_blank;
        after_blank = matches!(c, ' ' | '\n');
        match c {
            ' ' | '\t' | '\n' => words.extend(word.take()),
            _ if starts_comment => skip_comment(&mut chars),
            '\\' => match chars.next() {
                Some('\n') => {}
                Some(escaped) => word.get_or_insert_default().push(escaped),
                None => word.get_or_insert_default().push('\\'),
            },
            '\'' => single_quoted(&mut chars, word.get_or_insert_default())?,
            '"' => double_quoted(&mut chars, word.get_or_insert_default())?,
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    (!words.is_empty()).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_split_as_glib_parses_an_exec_line() {
        let cases: [(&str, Option<&[&str]>); 11] = [
            ("htop", Some(&["htop"])),
            ("  nvim   %F ", Some(&["nvim", "%F"])),
            (
                "sh -c 'echo $HOME; ls'",
                Some(&["sh", "-c", "echo $HOME; ls"]),
            ),
            (r#"a "b \$c \x" d\ e"#, Some(&["a", r"b $c \x", "d e"])),
            ("a 'open", None),
            ("", None),
            ("   ", None),
            ("a # rest is a comment", Some(&["a"])),
            ("a#b", Some(&["a#b"])),
            ("a\t#b", Some(&["a", "#b"])),
            ("x \\\ny", Some(&["x", "y"])),
        ];
        for (line, want) in cases {
            let want = want.map(|w| w.iter().map(ToString::to_string).collect::<Vec<_>>());
            assert_eq!(shell_argv(line), want, "{line:?}");
        }
    }
}
