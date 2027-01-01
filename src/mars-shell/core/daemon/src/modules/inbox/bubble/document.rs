use serde_json::{Map, Value};

use super::super::look::{int, text};
use super::whole;
use crate::modules::files::mime::MimeDb;
use crate::util::py;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DocKind {
    Pdf,
    Sheet,
    Slides,
    Archive,
    Text,
    File,
}

impl DocKind {
    fn name(self) -> &'static str {
        match self {
            DocKind::Pdf => "pdf",
            DocKind::Sheet => "sheet",
            DocKind::Slides => "slides",
            DocKind::Archive => "archive",
            DocKind::Text => "text",
            DocKind::File => "file",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            DocKind::Pdf => "\u{F0226}",
            DocKind::Sheet => "\u{F021B}",
            DocKind::Slides => "\u{F0227}",
            DocKind::Archive => "\u{F05C4}",
            DocKind::Text => "\u{F0219}",
            DocKind::File => "\u{F0214}",
        }
    }
}

fn type_description(mime: &str) -> String {
    MimeDb::installed()
        .description(mime)
        .unwrap_or_else(|| format!("{mime} type"))
}

pub(super) fn kind_of(mime: &str, name: &str) -> (DocKind, String) {
    let extension = name
        .rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_lowercase());
    let ext = extension.as_str();
    let upper_or = |fallback: &str| {
        if ext.is_empty() {
            fallback.to_string()
        } else {
            ext.to_uppercase()
        }
    };
    if mime == "application/pdf" || ext == "pdf" {
        return (DocKind::Pdf, "PDF".into());
    }
    if mime.contains("spreadsheet")
        || mime.contains("excel")
        || matches!(ext, "xls" | "xlsx" | "ods" | "csv")
    {
        return (DocKind::Sheet, upper_or("Sheet"));
    }
    if mime.contains("presentation")
        || mime.contains("powerpoint")
        || matches!(ext, "ppt" | "pptx" | "odp" | "key")
    {
        return (DocKind::Slides, upper_or("Slides"));
    }
    let archive_mime = matches!(
        mime,
        "application/zip" | "application/x-7z-compressed" | "application/x-rar-compressed"
    );
    if archive_mime || matches!(ext, "zip" | "7z" | "rar" | "tar" | "gz") {
        return (DocKind::Archive, ext.to_uppercase());
    }
    if mime.starts_with("text/") || matches!(ext, "txt" | "md" | "doc" | "docx" | "odt" | "rtf") {
        return (DocKind::Text, upper_or("Text"));
    }
    if !ext.is_empty() {
        return (DocKind::File, ext.to_uppercase());
    }
    let what = if mime.is_empty() {
        "File".to_string()
    } else {
        type_description(mime)
    };
    (DocKind::File, what)
}

pub(crate) fn file_glyph(mime: &str, name: &str) -> &'static str {
    kind_of(mime, name).0.glyph()
}

pub(super) fn document_fields(m: &Map<String, Value>, out: &mut Map<String, Value>) {
    let name = Some(text(m, "title"))
        .filter(|t| !t.is_empty())
        .unwrap_or("Document");
    let (kind, what) = kind_of(text(m, "mime"), name);
    let mut said: Vec<String> = Vec::new();
    if !what.is_empty() {
        said.push(what);
    }
    let pages = int(m.get("pages"));
    if pages != 0 {
        said.push(format!("{pages} page{}", if pages == 1 { "" } else { "s" }));
    }
    if py::truthy_opt(m.get("size")) {
        out.insert("doc_size".into(), whole(m, "size").into());
    }
    out.insert("doc_kind".into(), kind.name().into());
    out.insert("doc_line".into(), said.join(" · ").into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alias_is_described_as_the_type_it_stands_for() {
        let gzip = kind_of("application/gzip", "Q3 report");
        assert_ne!(gzip.1, "application/gzip type");
        assert_eq!(kind_of("application/x-gzip", "Q3 report"), gzip);
    }
}
