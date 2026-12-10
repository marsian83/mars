use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::entry::{Action, Entry};
use crate::util::shell_words::shell_argv;

const ANY_EXECUTE_BIT: u32 = 0o111;

#[must_use]
pub(super) fn entry(id: &str, text: &str, langs: &[String], path: &[PathBuf]) -> Option<Entry> {
    let fields = group(text, "Desktop Entry");
    let field = |key: &str| fields.get(key).map(String::as_str);
    if field("Type") != Some("Application") || field("Hidden") == Some("true") {
        return None;
    }
    if let Some(try_exec) = field("TryExec").filter(|program| !program.is_empty())
        && !installed(try_exec, path)
    {
        return None;
    }
    if let Some(exec) = field("Exec").filter(|exec| !exec.is_empty()) {
        let program = shell_argv(exec)?.into_iter().next()?;
        if !installed(&program, path) {
            return None;
        }
    }
    let translated = |key: &str| localized(&fields, key, langs);
    let name = translated("Name").unwrap_or_default();
    Some(Entry {
        id: id.to_string(),
        display_name: translated("X-GNOME-FullName").unwrap_or_else(|| name.clone()),
        name,
        generic_name: translated("GenericName").unwrap_or_default(),
        keywords: semicolon_list(translated("Keywords").as_deref()),
        executable: field("Exec").map(executable_word).unwrap_or_default(),
        exec: field("Exec").unwrap_or_default().to_string(),
        icon: translated("Icon")
            .filter(|icon| !icon.is_empty())
            .map(|icon| icon_string(&icon)),
        glyph: field("X-Mars-Glyph")
            .filter(|glyph| !glyph.is_empty())
            .map(String::from),
        wm_class: field("StartupWMClass")
            .filter(|class| !class.is_empty())
            .map(String::from),
        terminal: field("Terminal") == Some("true"),
        dbus_activatable: field("DBusActivatable") == Some("true"),
        no_display: field("NoDisplay") == Some("true"),
        only_show_in: semicolon_list(field("OnlyShowIn")),
        not_show_in: semicolon_list(field("NotShowIn")),
        actions: actions(text, field("Actions"), langs),
        mime_types: semicolon_list(field("MimeType")),
        categories: semicolon_list(field("Categories")),
        data_dir: PathBuf::new(),
        file: PathBuf::new(),
        working_dir: field("Path")
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from),
    })
}

fn actions(text: &str, listed: Option<&str>, langs: &[String]) -> Vec<Action> {
    semicolon_list(listed)
        .into_iter()
        .map(|id| {
            let fields = group(text, &format!("Desktop Action {id}"));
            Action {
                label: localized(&fields, "Name", langs).unwrap_or_default(),
                exec: fields.get("Exec").cloned().unwrap_or_default(),
                id,
            }
        })
        .collect()
}

#[must_use]
pub fn semicolon_list(value: Option<&str>) -> Vec<String> {
    value
        .map(|value| {
            value
                .split(';')
                .filter(|item| !item.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn executable_word(exec: &str) -> String {
    exec.trim_start_matches(' ')
        .split(' ')
        .next()
        .unwrap_or("")
        .to_string()
}

#[must_use]
#[expect(
    clippy::implicit_hasher,
    reason = "the fields are always a parsed entry's, kept in the std map"
)]
pub fn localized(fields: &HashMap<String, String>, key: &str, langs: &[String]) -> Option<String> {
    langs
        .iter()
        .find_map(|lang| fields.get(&format!("{key}[{lang}]")))
        .or_else(|| fields.get(key))
        .cloned()
}

#[must_use]
pub fn icon_string(icon: &str) -> String {
    if icon.starts_with('/') {
        return icon.to_string();
    }
    match icon.rsplit_once('.') {
        Some((stem, "png" | "xpm" | "svg")) => stem.to_string(),
        _ => icon.to_string(),
    }
}

#[must_use]
fn group(text: &str, name: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == format!("[{name}]");
        } else if inside
            && !line.starts_with('#')
            && let Some((key, value)) = line.split_once('=')
        {
            out.insert(key.trim().to_string(), unescape(value.trim()));
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

#[must_use]
pub fn installed(program: &str, path: &[PathBuf]) -> bool {
    if program.contains('/') {
        return is_executable(Path::new(program));
    }
    path.iter().any(|dir| is_executable(&dir.join(program)))
}

fn is_executable(path: &Path) -> bool {
    path.metadata().is_ok_and(|metadata| {
        metadata.is_file() && metadata.permissions().mode() & ANY_EXECUTE_BIT != 0
    })
}
