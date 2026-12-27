use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub top: PathBuf,
    pub file_system: String,
    pub source: String,
    pub super_options: String,
    pub read_only: bool,
}

#[must_use]
pub fn mounts(table: impl AsRef<[u8]>) -> Vec<Mount> {
    table
        .as_ref()
        .split(|byte| *byte == b'\n')
        .filter_map(mount_line)
        .collect()
}

fn mount_line(line: &[u8]) -> Option<Mount> {
    let split = line.windows(3).position(|window| window == b" - ")?;
    let (before, after) = (&line[..split], &line[split + 3..]);
    let fields: Vec<&[u8]> = before.split(|byte| *byte == b' ').collect();
    let read_only = fields
        .get(5)?
        .split(|byte| *byte == b',')
        .any(|option| option == b"ro");
    let mut described = after.split(|byte| *byte == b' ');
    let file_system = String::from_utf8_lossy(described.next()?).into_owned();
    let source = PathBuf::from(OsString::from_vec(unescape_octal(described.next()?)));
    let super_options = String::from_utf8_lossy(described.next().unwrap_or_default()).into_owned();
    Some(Mount {
        top: PathBuf::from(OsString::from_vec(unescape_octal(fields.get(4)?))),
        file_system,
        source: source.to_string_lossy().into_owned(),
        super_options,
        read_only,
    })
}

fn unescape_octal(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    let mut at = 0;
    while at < field.len() {
        let code = (field[at] == b'\\')
            .then(|| field.get(at + 1..at + 4))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        if let Some(code) = code {
            out.push(code);
            at += 4;
        } else {
            out.push(field[at]);
            at += 1;
        }
    }
    out
}

#[must_use]
pub fn mount_of<'table>(mounts: &'table [Mount], path: &Path) -> Option<&'table Mount> {
    mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.top))
        .max_by_key(|mount| mount.top.as_os_str().len())
}
