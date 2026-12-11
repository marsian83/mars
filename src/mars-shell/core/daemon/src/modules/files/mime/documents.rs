use super::kind::Kind;

const DOCUMENT_TYPES: &[(&str, Kind)] = &[
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml",
        Kind::Document,
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml",
        Kind::Spreadsheet,
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml",
        Kind::Slides,
    ),
    (
        "application/vnd.oasis.opendocument.spreadsheet",
        Kind::Spreadsheet,
    ),
    (
        "application/vnd.oasis.opendocument.presentation",
        Kind::Slides,
    ),
    ("application/vnd.oasis.opendocument", Kind::Document),
    ("application/vnd.sun.xml.calc", Kind::Spreadsheet),
    ("application/vnd.sun.xml.impress", Kind::Slides),
    ("application/vnd.sun.xml", Kind::Document),
    ("application/vnd.ms-excel", Kind::Spreadsheet),
    ("application/vnd.ms-powerpoint", Kind::Slides),
    ("application/vnd.ms-word", Kind::Document),
    ("application/vnd.ms-xpsdocument", Kind::Document),
    ("application/msword", Kind::Document),
    ("application/oxps", Kind::Document),
    ("application/rtf", Kind::Document),
    ("application/epub+zip", Kind::Document),
];

pub(super) const GENERIC_PARENTS: [&str; 2] = ["application/zip", "text/plain"];

#[must_use]
pub(super) fn document_kind(mime: &str) -> Option<Kind> {
    DOCUMENT_TYPES
        .iter()
        .find(|(prefix, _)| mime.starts_with(prefix))
        .map(|(_, kind)| *kind)
}
