/// A chat's last line is one line, and short: a forwarded essay must not ride along in
/// every list.
const PREVIEW_CHARS: usize = 140;

/// A media message's text: what it is, then its caption after ": " when it has one.
pub fn labelled(label: &str, caption: &str) -> String {
    if caption.trim().is_empty() {
        label.to_string()
    } else {
        format!("{label}: {caption}")
    }
}

/// `text` as one short line.
pub fn preview(text: &str) -> String {
    let mut line = String::with_capacity(PREVIEW_CHARS + 4);
    let mut count = 0;
    for word in text.split_whitespace() {
        if count > 0 {
            line.push(' ');
            count += 1;
        }
        for c in word.chars() {
            if count >= PREVIEW_CHARS {
                line.push('…');
                return line;
            }
            line.push(c);
            count += 1;
        }
    }
    line
}

/// What stands for a chat we have no name for: the number, or the id's first part.
/// Bytes as lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_is_one_short_line() {
        assert_eq!(preview("a\n\n  b\tc"), "a b c");
        let long = "x".repeat(500);
        let short = preview(&long);
        assert_eq!(short.chars().count(), PREVIEW_CHARS + 1);
        assert!(short.ends_with('…'));
        assert_eq!(preview("नमस्ते दुनिया"), "नमस्ते दुनिया");
    }
}
