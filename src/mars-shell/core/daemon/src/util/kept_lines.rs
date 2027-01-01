use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;

use crate::util::atomic_file::{Link, write_atomically};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptLines {
    lines: Vec<Vec<u8>>,
}

struct KeyLine<'file> {
    group: &'file str,
    at: usize,
    key: &'file str,
    value: &'file str,
}

impl KeptLines {
    #[must_use]
    pub fn parse(text: &[u8]) -> KeptLines {
        KeptLines {
            lines: text
                .split_inclusive(|byte| *byte == b'\n')
                .map(|line| without_line_end(line).to_vec())
                .collect(),
        }
    }

    pub fn read(path: &Path) -> io::Result<Option<KeptLines>> {
        match fs::read(path) {
            Ok(text) => Ok(Some(KeptLines::parse(&text))),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    #[must_use]
    pub fn text(&self) -> Vec<u8> {
        let mut text = self.lines.join(&b'\n');
        text.push(b'\n');
        text
    }

    #[must_use]
    pub fn lines(&self) -> &[Vec<u8>] {
        &self.lines
    }

    pub fn values<'file>(
        &'file self,
        group: &'file str,
    ) -> impl Iterator<Item = (&'file str, &'file str)> {
        self.key_lines()
            .filter(move |line| line.group == group)
            .map(|line| (line.key, line.value))
    }

    fn key_lines(&self) -> impl Iterator<Item = KeyLine<'_>> {
        let mut group = None;
        self.lines.iter().enumerate().filter_map(move |(at, line)| {
            let line = line.trim_ascii();
            if let Some(name) = line.strip_prefix(b"[") {
                group = name
                    .strip_suffix(b"]")
                    .and_then(|name| str::from_utf8(name).ok());
                return None;
            }
            if line.starts_with(b"#") {
                return None;
            }
            let (key, value) = str::from_utf8(line).ok()?.split_once('=')?;
            Some(KeyLine {
                group: group?,
                at,
                key: key.trim(),
                value: value.trim(),
            })
        })
    }

    pub fn set(&mut self, group: &str, key: &str, value: Option<&str>) {
        self.set_where(group, |known| known == key, key, value);
    }

    pub fn set_where(
        &mut self,
        group: &str,
        is_key: impl Fn(&str) -> bool,
        key: &str,
        value: Option<&str>,
    ) {
        let matching: Vec<usize> = self
            .key_lines()
            .filter(|line| line.group == group && is_key(line.key))
            .map(|line| line.at)
            .collect();
        let dropped = match (value, matching.split_first()) {
            (Some(value), Some((&first, later))) => {
                self.lines[first] = format!("{key}={value}").into_bytes();
                later
            }
            (Some(value), None) => {
                self.insert_into(group, format!("{key}={value}").into_bytes());
                &[]
            }
            (None, _) => matching.as_slice(),
        };
        for &at in dropped.iter().rev() {
            self.lines.remove(at);
        }
    }

    fn insert_into(&mut self, group: &str, line: Vec<u8>) {
        let header = format!("[{group}]").into_bytes();
        let Some(header_at) = self
            .lines
            .iter()
            .position(|known| known.trim_ascii() == header)
        else {
            if self
                .lines
                .last()
                .is_some_and(|last| !last.trim_ascii().is_empty())
            {
                self.lines.push(Vec::new());
            }
            self.lines.push(header);
            self.lines.push(line);
            return;
        };
        let group_end = self.lines[header_at + 1..]
            .iter()
            .position(|known| known.trim_ascii_start().starts_with(b"["))
            .map_or(self.lines.len(), |offset| header_at + 1 + offset);
        let mut insert_at = group_end;
        while insert_at > header_at + 1 && self.lines[insert_at - 1].trim_ascii().is_empty() {
            insert_at -= 1;
        }
        self.lines.insert(insert_at, line);
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        write_atomically(path, &self.text(), Link::WriteTarget)
    }
}

fn without_line_end(line: &[u8]) -> &[u8] {
    let Some(line) = line.strip_suffix(b"\n") else {
        return line;
    };
    line.strip_suffix(b"\r").unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_key_keeps_every_other_line_and_drops_later_copies() {
        let mut file = KeptLines::parse(
            b"# mine\n[Desktop Entry]\nName=A\nName[de]=B\nHidden=false\nX-Foo=1\nHidden=true\n\n[Desktop Action x]\nHidden=1\n",
        );
        file.set("Desktop Entry", "Hidden", Some("true"));
        assert_eq!(
            file.text(),
            b"# mine\n[Desktop Entry]\nName=A\nName[de]=B\nHidden=true\nX-Foo=1\n\n[Desktop Action x]\nHidden=1\n"
        );
        file.set("Desktop Entry", "Hidden", None);
        assert_eq!(
            file.text(),
            b"# mine\n[Desktop Entry]\nName=A\nName[de]=B\nX-Foo=1\n\n[Desktop Action x]\nHidden=1\n"
        );
    }

    #[test]
    fn a_missing_key_goes_at_the_end_of_its_group_and_a_missing_group_at_the_end() {
        let mut file = KeptLines::parse(b"[A]\nx=1\n\n[B]\ny=2");
        file.set("A", "z", Some("3"));
        file.set("C", "w", Some("4"));
        assert_eq!(file.text(), b"[A]\nx=1\nz=3\n\n[B]\ny=2\n\n[C]\nw=4\n");
    }

    #[test]
    fn a_line_that_is_not_utf8_stays_byte_for_byte_and_names_no_key() {
        let mut file = KeptLines::parse(b"# caf\xe9\n[A]\nx=1\n[caf\xe9]\nx=2\nx=\xe9\n");
        file.set("A", "x", Some("3"));
        assert_eq!(
            file.text(),
            b"# caf\xe9\n[A]\nx=3\n[caf\xe9]\nx=2\nx=\xe9\n"
        );
    }
}
