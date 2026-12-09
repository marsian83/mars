use super::changes::Changes;

#[must_use]
pub(crate) fn rules(changes: &Changes, staged: &str) -> Vec<String> {
    let mut rules = Vec::new();
    for name in &changes.removes {
        rules.push(rule(&pattern_of(name), "", "HS"));
    }
    for (from, to) in &changes.renames {
        rules.push(rule(
            &pattern_of(from),
            &format!("\\1{}\\3", replaced(to)),
            "S",
        ));
    }
    if !changes.adds.is_empty() {
        let staged = format!("^{}/\\(.*\\)$", literal(staged));
        rules.push(rule(&staged, "\\1", "HS"));
    }
    rules
}

fn pattern_of(name: &str) -> String {
    format!("^\\(/*\\(\\./\\)*\\){}\\(/.*\\)*$", literal(name))
}

fn rule(pattern: &str, replacement: &str, flags: &str) -> String {
    let delimiter = [',', '|', '#', '%', '!', ':', ';', '=', '\u{1}']
        .into_iter()
        .find(|candidate| !pattern.contains(*candidate) && !replacement.contains(*candidate))
        .unwrap_or('\u{2}');
    format!("{delimiter}{pattern}{delimiter}{replacement}{delimiter}{flags}")
}

fn literal(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for character in name.chars() {
        if "\\.[]*^$".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn replaced(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for character in name.chars() {
        if character == '\\' || character == '~' {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}
