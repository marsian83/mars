use super::documents::document_kind;
use super::{FOLDER, MARKDOWN, UNKNOWN};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    Image,
    Video,
    Audio,
    Pdf,
    Document,
    Spreadsheet,
    Slides,
    Text,
    Code,
    Archive,
    Other,
}

const SPREADSHEETS: &[&str] = &["text/csv", "text/tab-separated-values"];
const DOCUMENTS: &[&str] = &["application/x-mobipocket-ebook", "image/vnd.djvu"];
const ARCHIVES: &[&str] = &[
    "application/zip",
    "application/x-tar",
    "application/gzip",
    "application/x-bzip2",
    "application/x-xz",
    "application/zstd",
    "application/x-7z-compressed",
    "application/vnd.rar",
    "application/x-rar",
    "application/x-cpio",
    "application/x-iso9660-image",
    "application/vnd.efi.iso",
    "application/x-lzma",
    "application/x-compress",
];
const TEXTS: &[&str] = &["text/plain", MARKDOWN];

impl Kind {
    pub(super) fn of(lineage: &[&str]) -> Kind {
        let any_of = |set: &[&str]| lineage.iter().any(|mime| set.contains(mime));
        let mime = lineage.first().copied().unwrap_or(UNKNOWN);
        let top = mime.split_once('/').map_or(mime, |(top, _)| top);
        if mime == FOLDER {
            return Kind::Folder;
        }
        if mime == "application/pdf" {
            return Kind::Pdf;
        }
        if let Some(kind) = lineage.iter().find_map(|mime| document_kind(mime)) {
            return kind;
        }
        if any_of(SPREADSHEETS) {
            return Kind::Spreadsheet;
        }
        if any_of(DOCUMENTS) {
            return Kind::Document;
        }
        match top {
            "image" => return Kind::Image,
            "video" => return Kind::Video,
            _ if mime == "application/x-matroska" => return Kind::Video,
            "audio" => return Kind::Audio,
            _ => {}
        }
        if any_of(ARCHIVES) {
            return Kind::Archive;
        }
        if TEXTS.contains(&mime) {
            return Kind::Text;
        }
        if top == "text" || any_of(&["text/plain"]) {
            return Kind::Code;
        }
        Kind::Other
    }

    #[must_use]
    pub(in super::super) fn as_str(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Pdf => "pdf",
            Kind::Document => "document",
            Kind::Spreadsheet => "spreadsheet",
            Kind::Slides => "slides",
            Kind::Text => "text",
            Kind::Code => "code",
            Kind::Archive => "archive",
            Kind::Other => "other",
        }
    }

    #[must_use]
    pub(in super::super) fn has_thumbnail(self) -> bool {
        matches!(self, Kind::Image | Kind::Video | Kind::Pdf)
    }
}
