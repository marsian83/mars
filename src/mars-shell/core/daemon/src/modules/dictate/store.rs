use std::fs;
use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::util::py;
use crate::util::xdg;

pub(super) const COMMENT_MARK: char = '#';
pub(super) const PUBLIC_FILE_MODE: u32 = 0o644;
pub(super) const PRIVATE_FILE_MODE: u32 = 0o600;

pub(super) fn data_dir() -> PathBuf {
    xdg::data().join("mars-dictate")
}

pub(super) fn not_utf8(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{} isn't UTF-8", path.display()),
    )
}

pub(super) fn replace_file(path: &Path, text: &str, mode: u32) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let temporary = path.with_file_name(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(mode)
        .open(&temporary)?;
    file.write_all(text.as_bytes())?;
    drop(file);
    fs::rename(&temporary, path)
}

pub(super) fn utf8_lines(path: &Path) -> Option<Vec<String>> {
    let Ok(bytes) = fs::read(path) else {
        return Some(Vec::new());
    };
    let text = String::from_utf8(bytes).ok()?;
    Some(
        py::splitlines(&text)
            .into_iter()
            .map(String::from)
            .collect(),
    )
}

pub(super) fn is_one_plain_line(text: &str) -> bool {
    py::splitlines(text).len() <= 1 && !text.contains('\t')
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Pair {
    pub key: String,
    pub value: String,
}

pub(super) struct Table {
    comments: Vec<String>,
    pub pairs: Vec<Pair>,
}

impl Table {
    pub(super) fn read(path: &Path) -> io::Result<Table> {
        let lines = utf8_lines(path).ok_or_else(|| not_utf8(path))?;
        let mut table = Table {
            comments: Vec::new(),
            pairs: Vec::new(),
        };
        for line in lines {
            if line.starts_with(COMMENT_MARK) {
                table.comments.push(line);
                continue;
            }
            let (key, value) = line.split_once('\t').unwrap_or((&line, ""));
            let key = py::strip(key);
            if !key.is_empty() && !value.is_empty() {
                table.set(key, value);
            }
        }
        Ok(table)
    }

    pub(super) fn set(&mut self, key: &str, value: &str) {
        match self.pairs.iter_mut().find(|pair| pair.key == key) {
            Some(pair) => value.clone_into(&mut pair.value),
            None => self.pairs.push(Pair {
                key: key.to_string(),
                value: value.to_string(),
            }),
        }
    }

    pub(super) fn save(mut self, path: &Path, header: &[&str]) -> io::Result<()> {
        self.pairs.sort();
        let mut lines: Vec<String> = if self.comments.is_empty() {
            header.iter().map(ToString::to_string).collect()
        } else {
            self.comments
        };
        lines.extend(
            self.pairs
                .into_iter()
                .map(|pair| format!("{}\t{}", pair.key, pair.value)),
        );
        replace_file(path, &format!("{}\n", lines.join("\n")), PUBLIC_FILE_MODE)
    }

    pub(super) fn rekeyed(self, key_of: impl Fn(&str) -> String) -> Table {
        let mut table = Table {
            comments: self.comments,
            pairs: Vec::new(),
        };
        for pair in self.pairs {
            table.set(&key_of(&pair.key), &pair.value);
        }
        table
    }
}
