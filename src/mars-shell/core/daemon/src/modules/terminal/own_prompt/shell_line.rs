use std::mem;
use std::str::CharIndices;

const ESCAPABLE_IN_DOUBLE_QUOTES: [char; 4] = ['"', '\\', '$', '`'];

pub(super) struct ShellLine<'line> {
    pub(super) code: &'line str,
    pub(super) commands: Vec<Vec<String>>,
}

#[derive(Default)]
struct Words {
    word: Option<String>,
    command: Vec<String>,
    commands: Vec<Vec<String>>,
}

impl Words {
    fn end_word(&mut self) {
        self.command.extend(self.word.take());
    }

    fn end_command(&mut self) {
        self.end_word();
        if !self.command.is_empty() {
            self.commands.push(mem::take(&mut self.command));
        }
    }

    fn push(&mut self, c: char) {
        self.word.get_or_insert_default().push(c);
    }

    fn opens_a_value(&self) -> bool {
        self.word
            .as_deref()
            .is_some_and(|word| word.ends_with('=') || word.ends_with('$'))
    }
}

pub(super) fn parsed(line: &str) -> ShellLine<'_> {
    let mut words = Words::default();
    let mut chars = line.char_indices();
    let mut code = line;
    while let Some((at, c)) = chars.next() {
        match c {
            '#' if words.word.is_none() => {
                code = &line[..at];
                break;
            }
            ' ' | '\t' => words.end_word(),
            '(' if words.opens_a_value() => {
                bracketed(&mut chars, words.word.get_or_insert_default());
            }
            ';' | '&' | '|' | '(' | ')' => words.end_command(),
            '\'' => single_quoted(&mut chars, words.word.get_or_insert_default()),
            '"' => double_quoted(&mut chars, words.word.get_or_insert_default()),
            '\\' => {
                if let Some((_, escaped)) = chars.next() {
                    words.push(escaped);
                }
            }
            c => words.push(c),
        }
    }
    words.end_command();
    ShellLine {
        code,
        commands: words.commands,
    }
}

fn single_quoted(chars: &mut CharIndices<'_>, word: &mut String) {
    for (_, c) in chars {
        if c == '\'' {
            return;
        }
        word.push(c);
    }
}

fn double_quoted(chars: &mut CharIndices<'_>, word: &mut String) {
    while let Some((_, c)) = chars.next() {
        match c {
            '"' => return,
            '\\' => match chars.next() {
                Some((_, escaped)) if ESCAPABLE_IN_DOUBLE_QUOTES.contains(&escaped) => {
                    word.push(escaped);
                }
                Some((_, other)) => {
                    word.push('\\');
                    word.push(other);
                }
                None => word.push('\\'),
            },
            c => word.push(c),
        }
    }
}

fn bracketed(chars: &mut CharIndices<'_>, word: &mut String) {
    word.push('(');
    let mut depth = 1_u32;
    for (_, c) in chars {
        word.push(c);
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_splits_into_commands_of_unquoted_words() {
        let line = parsed(r#"[ -n "$x" ] && PS1='a b; c' # PS1=no"#);
        assert_eq!(
            line.commands,
            [vec!["[", "-n", "$x", "]"], vec!["PS1=a b; c"]]
        );
        assert!(!line.code.contains("no"));
    }

    #[test]
    fn a_bracketed_value_stays_in_its_word() {
        let line = parsed(r#"PROMPT_COMMAND=("${PROMPT_COMMAND[@]}" mine); ls"#);
        assert_eq!(
            line.commands,
            [
                vec![r#"PROMPT_COMMAND=("${PROMPT_COMMAND[@]}" mine)"#],
                vec!["ls"]
            ]
        );
    }
}
