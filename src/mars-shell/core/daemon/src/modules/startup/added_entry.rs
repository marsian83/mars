use std::fmt::Write;

use super::autostart_file::{ADDED_BY_MARS, ENTRY_GROUP, EXEC};
use crate::util::desktop::Entry;

const RESERVED_IN_EXEC: [char; 19] = [
    ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')',
    '`',
];
const ESCAPED_IN_QUOTES: [char; 4] = ['"', '`', '$', '\\'];
pub(super) const MARS_APP: &str = "mars-app";
pub(super) const LOGIN: &str = "--login";

#[must_use]
pub(super) fn added_entry_text(app: &Entry) -> String {
    let mut text = format!("[{ENTRY_GROUP}]\nType=Application\n");
    let mut line = |key: &str, value: &str| {
        writeln!(text, "{key}={value}").expect("writing to a String never fails");
    };
    line("Name", &escaped(&app.name));
    if let Some(icon) = &app.icon {
        line("Icon", &escaped(icon));
    }
    line(EXEC, &login_exec(&app.id));
    line(ADDED_BY_MARS, "true");
    text
}

#[must_use]
pub(super) fn login_exec(app_id: &str) -> String {
    escaped(&format!("{MARS_APP} {LOGIN} {}", exec_word(app_id)))
}

fn exec_word(word: &str) -> String {
    let word = word.replace('%', "%%");
    if !word.contains(RESERVED_IN_EXEC) {
        return word;
    }
    let mut quoted = String::from('"');
    for c in word.chars() {
        if ESCAPED_IN_QUOTES.contains(&c) {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

fn escaped(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}
