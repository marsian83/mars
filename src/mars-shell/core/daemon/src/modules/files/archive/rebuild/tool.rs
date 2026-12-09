use std::ffi::c_int;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::names::Spelling;

const SIGNED_PACKAGES: &[&str] = &["apk", "jar", "xpi", "ipa", "aab"];
const FORMAT_FAMILY: c_int = 0xff_0000;
const TAR_FORMATS: c_int = 0x3_0000;
const ZIP_FORMATS: c_int = 0x5_0000;
const SEVEN_ZIP_FORMATS: c_int = 0xe_0000;
const NO_FILTER: c_int = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tool {
    SevenZip,
    Tar(Compression),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Compression {
    None,
    Gzip,
    Bzip2,
    Compress,
    Lzma,
    Xz,
    Lzip,
    Lz4,
    Zstd,
}

impl Tool {
    #[must_use]
    pub(crate) fn writing(format_code: c_int, filter_codes: &[c_int]) -> Option<Tool> {
        let filters: Vec<c_int> = filter_codes
            .iter()
            .copied()
            .filter(|&code| code != NO_FILTER)
            .collect();
        match (format_code & FORMAT_FAMILY, filters.as_slice()) {
            (ZIP_FORMATS | SEVEN_ZIP_FORMATS, []) => Some(Tool::SevenZip),
            (TAR_FORMATS, []) => Some(Tool::Tar(Compression::None)),
            (TAR_FORMATS, [code]) => Compression::of(*code).map(Tool::Tar),
            _ => None,
        }
    }

    #[must_use]
    pub(crate) fn is_signed_package(archive: &Path) -> bool {
        archive
            .extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| {
                SIGNED_PACKAGES
                    .iter()
                    .any(|signed| signed.eq_ignore_ascii_case(suffix))
            })
    }

    #[must_use]
    pub(crate) fn listed_in(done: &Value) -> Option<Tool> {
        serde_json::from_value(done["tool"].clone()).unwrap_or(None)
    }

    #[must_use]
    pub(crate) fn matches_names(self, spelling: Spelling) -> bool {
        match self {
            Tool::SevenZip => spelling == Spelling::AsShown,
            Tool::Tar(_) => spelling != Spelling::Altered,
        }
    }
}

impl Compression {
    fn of(filter_code: c_int) -> Option<Compression> {
        Some(match filter_code {
            1 => Compression::Gzip,
            2 => Compression::Bzip2,
            3 => Compression::Compress,
            5 => Compression::Lzma,
            6 => Compression::Xz,
            9 => Compression::Lzip,
            13 => Compression::Lz4,
            14 => Compression::Zstd,
            _ => return None,
        })
    }

    pub(super) fn switches(self) -> &'static [&'static str] {
        match self {
            Compression::None => &[],
            Compression::Gzip => &["-z"],
            Compression::Bzip2 => &["-j"],
            Compression::Compress => &["-Z"],
            Compression::Lzma => &["--lzma"],
            Compression::Xz => &["-J", "--options", "xz:threads=0"],
            Compression::Lzip => &["--lzip"],
            Compression::Lz4 => &["--lz4"],
            Compression::Zstd => &["--zstd", "--options", "zstd:threads=0"],
        }
    }
}
