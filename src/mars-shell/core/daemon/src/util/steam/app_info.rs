use std::collections::HashMap;
use std::fs;
use std::path::Path;

const MAGIC_WITH_KEY_TABLE: u32 = 0x0756_4429;
const RECORD_HEADER_BYTES: usize = 60;
const COMMON: [&str; 2] = ["appinfo", "common"];
const SECTION: u8 = 0;
const TEXT: u8 = 1;
const INT32: u8 = 2;
const FLOAT32: u8 = 3;
const POINTER: u8 = 4;
const COLOR: u8 = 6;
const UINT64: u8 = 7;
const SECTION_END: u8 = 8;
const INT64: u8 = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppInfo {
    pub kind: String,
    pub icon: String,
}

struct Reader<'bytes> {
    bytes: &'bytes [u8],
    at: usize,
}

impl<'bytes> Reader<'bytes> {
    fn take(&mut self, count: usize) -> Option<&'bytes [u8]> {
        let end = self.at.checked_add(count)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn index(&mut self) -> Option<usize> {
        usize::try_from(self.u32()?).ok()
    }

    fn text(&mut self) -> Option<String> {
        let rest = self.bytes.get(self.at..)?;
        let length = rest.iter().position(|&byte| byte == 0)?;
        self.at += length + 1;
        Some(String::from_utf8_lossy(&rest[..length]).into_owned())
    }
}

#[must_use]
pub fn of_every_app(root: &Path) -> HashMap<String, AppInfo> {
    fs::read(root.join("appcache/appinfo.vdf"))
        .ok()
        .and_then(|bytes| apps(&bytes))
        .unwrap_or_default()
}

fn apps(bytes: &[u8]) -> Option<HashMap<String, AppInfo>> {
    let mut records = Reader { bytes, at: 0 };
    if records.u32()? != MAGIC_WITH_KEY_TABLE {
        return None;
    }
    let _universe = records.u32()?;
    let keys = key_names(bytes, usize::try_from(records.u64()?).ok()?)?;
    let mut found = HashMap::new();
    loop {
        let app_id = records.u32()?;
        if app_id == 0 {
            return Some(found);
        }
        let size = records.index()?;
        let mut values = Reader {
            bytes: records.take(size)?,
            at: RECORD_HEADER_BYTES,
        };
        let mut info = AppInfo::default();
        if section(&mut values, &keys, &mut Vec::new(), &mut info).is_some() {
            found.insert(app_id.to_string(), info);
        }
    }
}

fn key_names(bytes: &[u8], at: usize) -> Option<Vec<String>> {
    let mut table = Reader { bytes, at };
    let count = table.u32()?;
    (0..count).map(|_| table.text()).collect()
}

fn section<'keys>(
    values: &mut Reader<'_>,
    keys: &'keys [String],
    path: &mut Vec<&'keys str>,
    info: &mut AppInfo,
) -> Option<()> {
    loop {
        let kind = values.byte()?;
        if kind == SECTION_END {
            return Some(());
        }
        let key = keys.get(values.index()?)?.as_str();
        match kind {
            SECTION => {
                path.push(key);
                section(values, keys, path, info)?;
                path.pop();
            }
            TEXT => {
                let text = values.text()?;
                match key {
                    "type" if *path == COMMON => info.kind = text,
                    "icon" if *path == COMMON => info.icon = text,
                    _ => {}
                }
            }
            INT32 | FLOAT32 | POINTER | COLOR => {
                values.take(4)?;
            }
            UINT64 | INT64 => {
                values.take(8)?;
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use mars_core_testkit::steam_app_info::encoded;

    use super::*;

    #[test]
    fn kind_and_icon_come_from_each_apps_common_section() {
        let found = apps(&encoded(&[
            (70, "Game", "aa11"),
            (1_493_710, "Tool", "bb22"),
        ]))
        .unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(
            found["70"],
            AppInfo {
                kind: "Game".into(),
                icon: "aa11".into()
            }
        );
        assert_eq!(found["1493710"].kind, "Tool");
    }

    #[test]
    fn a_file_of_another_format_version_names_no_apps() {
        let mut bytes = encoded(&[(70, "Game", "aa11")]);
        bytes[0] = 0x28;
        assert_eq!(apps(&bytes), None);
    }

    #[test]
    fn a_file_cut_short_names_no_apps() {
        let bytes = encoded(&[(70, "Game", "aa11")]);
        assert_eq!(apps(&bytes[..bytes.len() / 2]), None);
    }
}
