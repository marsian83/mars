#[must_use]
pub(super) fn one_line(text: &str, longest: usize) -> Option<String> {
    cut(&visible_words(text), longest)
}

#[must_use]
pub(super) fn paragraphs(text: &str, longest: usize) -> Option<String> {
    let lines: Vec<String> = text.lines().map(visible_words).collect();
    cut(lines.join("\n").trim(), longest)
}

#[must_use]
pub(super) fn label(text: &str, longest: usize) -> Option<String> {
    one_line(&without_mnemonics(text), longest)
}

fn visible_words(text: &str) -> String {
    let visible: String = text
        .chars()
        .filter(|letter| letter.is_whitespace() || !hides(*letter))
        .collect();
    visible.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn hides(letter: char) -> bool {
    letter.is_control()
        || matches!(
            letter,
            '\u{61c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

fn cut(text: &str, longest: usize) -> Option<String> {
    let kept: String = text.chars().take(longest).collect();
    let kept = kept.trim_end();
    (!kept.is_empty()).then(|| kept.to_string())
}

fn without_mnemonics(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter != '_' {
            plain.push(letter);
        } else if let Some(marked) = letters.next() {
            plain.push(marked);
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_and_bidi_characters_are_dropped() {
        assert_eq!(
            one_line("a\u{202e}b\u{1b}[31mc\u{2066}d\u{200f}\u{61c}e\0", 100).as_deref(),
            Some("ab[31mcde")
        );
    }

    #[test]
    fn one_line_joins_lines_and_spaces() {
        assert_eq!(
            one_line("  two\r\nlines\u{2028}\tand \u{202d} more\u{85}", 100).as_deref(),
            Some("two lines and more")
        );
    }

    #[test]
    fn paragraphs_keep_their_line_breaks() {
        assert_eq!(
            paragraphs("\nUnlock the key:\r\n\"Alice\"\n\nID 1234\n", 100).as_deref(),
            Some("Unlock the key:\n\"Alice\"\n\nID 1234")
        );
    }

    #[test]
    fn long_text_is_cut_by_letters_not_bytes() {
        assert_eq!(one_line(&"é".repeat(50), 40), Some("é".repeat(40)));
        assert_eq!(paragraphs(&"x\n".repeat(50), 4).as_deref(), Some("x\nx"));
    }

    #[test]
    fn nothing_visible_is_no_text() {
        assert_eq!(one_line("", 40), None);
        assert_eq!(one_line(" \u{202e}\n\u{7} ", 40), None);
        assert_eq!(paragraphs("\n\n\u{200e}\n", 40), None);
        assert_eq!(label("_", 40), None);
    }

    #[test]
    fn mnemonic_marks_leave_labels() {
        assert_eq!(label("_OK", 40).as_deref(), Some("OK"));
        assert_eq!(label("Save _as", 40).as_deref(), Some("Save as"));
        assert_eq!(label("snake__case", 40).as_deref(), Some("snake_case"));
    }
}
