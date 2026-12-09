pub(crate) fn first_url(text: &str) -> Option<&str> {
    let start = ["https://", "http://", "www."]
        .iter()
        .filter_map(|p| find_word_start(text, p))
        .min()?;
    let rest = &text[start..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let url =
        rest[..end].trim_end_matches(['.', ',', '!', '?', ':', ';', ')', ']', '}', '\'', '"', '>']);
    (url.len() > 8 && url.contains('.')).then_some(url)
}

fn find_word_start(text: &str, prefix: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(prefix) {
        let at = from + i;
        if at == 0 || !text[..at].chars().last().is_some_and(char::is_alphanumeric) {
            return Some(at);
        }
        from = at + prefix.len();
    }
    None
}
