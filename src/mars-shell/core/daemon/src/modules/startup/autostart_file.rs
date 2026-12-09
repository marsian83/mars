use std::collections::HashMap;
use std::fs;
use std::mem;
use std::path::PathBuf;
use std::str;

pub(super) const ENTRY_GROUP: &str = "Desktop Entry";
pub(super) const HIDDEN: &str = "Hidden";
pub(super) const SKIP: &str = "X-systemd-skip";
pub(super) const ADDED_BY_MARS: &str = "X-Mars-Added";
pub(super) const EXEC: &str = "Exec";
const BOOLEAN_KEYS: [&str; 2] = [HIDDEN, SKIP];
const STRING_KEYS: [&str; 8] = [
    "Name",
    "Exec",
    "Path",
    "TryExec",
    "Type",
    "AutostartCondition",
    "X-KDE-autostart-condition",
    "X-GNOME-Autostart-Phase",
];
const LIST_KEYS: [&str; 2] = ["OnlyShowIn", "NotShowIn"];
const LIST_SEPARATOR: char = ';';
const COMMENT_MARKS: [u8; 2] = *b"#;";
const BYTE_ORDER_MARK: &[u8] = b"\xef\xbb\xbf";
const TRUE_WORDS: [&str; 6] = ["1", "yes", "y", "true", "t", "on"];
const FALSE_WORDS: [&str; 6] = ["0", "no", "n", "false", "f", "off"];

#[derive(Debug)]
pub(super) struct AutostartFile {
    pub path: PathBuf,
    pub fields: HashMap<String, String>,
    pub unreadable: bool,
}

impl AutostartFile {
    #[must_use]
    pub(super) fn read(path: PathBuf) -> AutostartFile {
        match fs::read(&path) {
            Ok(bytes) => AutostartFile::parse(path, &bytes),
            Err(_) => AutostartFile {
                path,
                fields: HashMap::new(),
                unreadable: true,
            },
        }
    }

    #[must_use]
    pub(super) fn parse(path: PathBuf, bytes: &[u8]) -> AutostartFile {
        let fields = entry_fields(bytes);
        AutostartFile {
            path,
            unreadable: fields.is_none(),
            fields: fields.unwrap_or_default(),
        }
    }

    #[must_use]
    pub(super) fn field(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }

    #[must_use]
    pub(super) fn flag(&self, key: &str) -> bool {
        self.field(key).and_then(boolean) == Some(true)
    }

    #[must_use]
    pub(super) fn hidden(&self) -> bool {
        self.unreadable || self.flag(HIDDEN)
    }

    #[must_use]
    pub(super) fn is_stub(&self) -> bool {
        !self.unreadable && self.fields.keys().all(|key| key == HIDDEN)
    }

    #[must_use]
    pub(super) fn added_by_mars(&self) -> bool {
        self.flag(ADDED_BY_MARS)
    }
}

fn entry_fields(bytes: &[u8]) -> Option<HashMap<String, String>> {
    let mut fields = HashMap::new();
    let mut inside = false;
    for line in logical_lines(bytes.strip_prefix(BYTE_ORDER_MARK).unwrap_or(bytes)) {
        let line = str::from_utf8(&line).ok()?;
        if let Some(header) = line.strip_prefix('[') {
            inside = header.strip_suffix(']')? == ENTRY_GROUP;
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && inside
        {
            keep(&mut fields, key.trim(), value.trim())?;
        }
    }
    Some(fields)
}

fn logical_lines(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    let mut continued: Option<Vec<u8>> = None;
    for raw in bytes.split(|byte| *byte == b'\n') {
        let trimmed = raw.trim_ascii();
        let comment = trimmed
            .first()
            .is_some_and(|first| COMMENT_MARKS.contains(first));
        if continued.is_none() && (trimmed.is_empty() || comment) {
            continue;
        }
        let mut line = continued.take().unwrap_or_default();
        line.extend_from_slice(raw);
        if ends_in_open_escape(&line) {
            line.pop();
            line.push(b' ');
            continued = Some(line);
            continue;
        }
        lines.push(line.trim_ascii().to_vec());
    }
    lines.extend(continued.map(|line| line.trim_ascii().to_vec()));
    lines.retain(|line| !line.is_empty());
    lines
}

fn ends_in_open_escape(line: &[u8]) -> bool {
    let backslashes = line.iter().rev().take_while(|byte| **byte == b'\\').count();
    backslashes % 2 == 1
}

fn keep(fields: &mut HashMap<String, String>, key: &str, value: &str) -> Option<()> {
    if BOOLEAN_KEYS.contains(&key) {
        boolean(value)?;
        fields.insert(key.to_string(), value.to_string());
        return Some(());
    }
    if fields.contains_key(key) {
        return Some(());
    }
    let kept = if STRING_KEYS.contains(&key) {
        Some(unescaped(value)?)
    } else if LIST_KEYS.contains(&key) {
        list(value)
    } else {
        Some(unescaped(value).unwrap_or_else(|| value.to_string()))
    };
    if let Some(kept) = kept {
        fields.insert(key.to_string(), kept);
    }
    Some(())
}

fn unescaped(value: &str) -> Option<String> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next()? {
            's' => ' ',
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '\\' => '\\',
            ';' => ';',
            _ => return None,
        });
    }
    Some(out)
}

fn list(value: &str) -> Option<String> {
    let mut items = Vec::new();
    let mut item = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                item.push('\\');
                item.push(chars.next()?);
            }
            LIST_SEPARATOR => items.push(mem::take(&mut item)),
            other => item.push(other),
        }
    }
    items.push(item);
    let items = items
        .iter()
        .filter(|item| !item.is_empty())
        .map(|item| unescaped(item))
        .collect::<Option<Vec<String>>>()?;
    Some(items.join(";"))
}

fn boolean(value: &str) -> Option<bool> {
    let said = |words: &[&str]| words.iter().any(|word| word.eq_ignore_ascii_case(value));
    if said(&TRUE_WORDS) {
        Some(true)
    } else if said(&FALSE_WORDS) {
        Some(false)
    } else {
        None
    }
}
