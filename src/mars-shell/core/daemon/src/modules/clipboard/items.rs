use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;
use serde_json::json;
use sha1::Digest;
use sha1::Sha1;

use super::swatch;
use crate::util::file_uri;
use crate::util::py;
use crate::util::xdg;

const ICON_TEXT: &str = "\u{F014D}";
const ICON_FILE: &str = "\u{F0214}";
const ICON_FOLDER: &str = "\u{F024B}";
const ICON_IMAGE: &str = "\u{F02E9}";
const CACHE_HASH_CHARS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FileKind {
    Folder,
    Video,
    Image,
    Audio,
    Pdf,
    File,
}

impl FileKind {
    const BY_EXTENSION: [(FileKind, &'static [&'static str]); 4] = [
        (FileKind::Video, &["mp4", "mkv", "webm", "mov", "avi"]),
        (
            FileKind::Image,
            &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"],
        ),
        (
            FileKind::Audio,
            &["mp3", "flac", "ogg", "opus", "wav", "m4a"],
        ),
        (FileKind::Pdf, &["pdf"]),
    ];

    #[must_use]
    fn of_path(path: &str, is_folder: &dyn Fn(&str) -> bool) -> FileKind {
        if is_folder(path) {
            return FileKind::Folder;
        }
        let (name, _) = name_and_parent(path);
        let extension = match name.rfind('.') {
            Some(dot) if dot > 0 => name[dot + 1..].to_lowercase(),
            _ => String::new(),
        };
        Self::BY_EXTENSION
            .iter()
            .find(|(_, extensions)| extensions.contains(&extension.as_str()))
            .map_or(FileKind::File, |(kind, _)| *kind)
    }

    #[must_use]
    pub(super) fn name(self) -> &'static str {
        match self {
            FileKind::Folder => "folder",
            FileKind::Video => "video",
            FileKind::Image => "image",
            FileKind::Audio => "audio",
            FileKind::Pdf => "pdf",
            FileKind::File => "file",
        }
    }

    #[must_use]
    pub(super) fn glyph(self) -> &'static str {
        match self {
            FileKind::Folder => ICON_FOLDER,
            FileKind::Video => "\u{F0567}",
            FileKind::Image => ICON_IMAGE,
            FileKind::Audio => "\u{F0386}",
            FileKind::Pdf => "\u{F0226}",
            FileKind::File => ICON_FILE,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Image {
    pub size: String,
    pub format: String,
    pub width: String,
    pub height: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CopiedFile {
    pub path: String,
    pub kind: FileKind,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Content {
    Text,
    Color,
    Image(Image),
    Files(Vec<CopiedFile>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Item {
    pub line: String,
    pub id: String,
    pub preview: String,
    pub content: Content,
    pub haystack: String,
}

pub(super) struct Row {
    pub glyph: Option<&'static str>,
    pub title: String,
    pub meta: Option<String>,
}

fn binary_preview() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^\[\[ binary data (?P<size>.+?) (?P<fmt>\w+) (?P<w>\d+)x(?P<h>\d+) \]\]$")
            .expect("the binary-data pattern is a valid regex")
    })
}

fn color_preview() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^\s*(#[0-9a-fA-F]{3}|#[0-9a-fA-F]{6}|#[0-9a-fA-F]{8}|rgba?\([\d\s.,%]+\))\s*$")
            .expect("the colour pattern is a valid regex")
    })
}

fn path_root(path: &str) -> &'static str {
    if path.starts_with("//") && !path.starts_with("///") {
        "//"
    } else if path.starts_with('/') {
        "/"
    } else {
        ""
    }
}

#[must_use]
fn normalized_path(path: &str) -> String {
    let parts: Vec<&str> = path
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let normalized = format!("{}{}", path_root(path), parts.join("/"));
    if normalized.is_empty() {
        ".".into()
    } else {
        normalized
    }
}

#[must_use]
fn name_and_parent(path: &str) -> (String, String) {
    let root = path_root(path);
    let root_or_dot = if root.is_empty() { "." } else { root };
    let rest = &path[root.len()..];
    if rest.is_empty() || rest == "." {
        return (String::new(), root_or_dot.into());
    }
    match rest.rfind('/') {
        Some(slash) => (
            rest[slash + 1..].into(),
            format!("{root}{}", &rest[..slash]),
        ),
        None => (rest.into(), root_or_dot.into()),
    }
}

fn is_cliphist_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_digit() || (!c.is_ascii() && c.is_numeric()))
}

#[must_use]
pub(super) fn is_folder_on_disk(path: &str) -> bool {
    Path::new(path).is_dir()
}

fn content_of(preview: &str, is_folder: &dyn Fn(&str) -> bool) -> Content {
    if let Some(found) = binary_preview().captures(preview) {
        return Content::Image(Image {
            size: found["size"].into(),
            format: found["fmt"].into(),
            width: found["w"].into(),
            height: found["h"].into(),
        });
    }
    let tokens = py::split(preview);
    if !tokens.is_empty() && tokens.iter().all(|t| t.starts_with("file://")) {
        let files = tokens
            .iter()
            .map(|uri| {
                let path = normalized_path(&file_uri::uri_path(uri).unwrap_or_default());
                let kind = FileKind::of_path(&path, is_folder);
                CopiedFile { path, kind }
            })
            .collect();
        return Content::Files(files);
    }
    if color_preview().is_match(preview) {
        return Content::Color;
    }
    Content::Text
}

#[must_use]
pub(super) fn classify(line: &str, is_folder: &dyn Fn(&str) -> bool) -> Option<Item> {
    let (id, preview) = line.split_once('\t').unwrap_or((line, ""));
    if !is_cliphist_id(id) {
        return None;
    }
    let content = content_of(preview, is_folder);
    let preview = match content {
        Content::Color => py::strip(preview),
        _ => preview,
    };
    let searched_as = match &content {
        Content::Image(image) => format!("image {}", image.format),
        Content::Color => "color colour".into(),
        Content::Files(files) => {
            let kinds: Vec<&str> = files.iter().map(|f| f.kind.name()).collect();
            kinds.join(" ")
        }
        Content::Text => String::new(),
    };
    Some(Item {
        line: line.into(),
        id: id.into(),
        preview: preview.into(),
        haystack: format!("{searched_as} {preview}").to_lowercase(),
        content,
    })
}

#[must_use]
pub(super) fn load(cliphist_output: &[u8], is_folder: &dyn Fn(&str) -> bool) -> Vec<Item> {
    py::splitlines(&String::from_utf8_lossy(cliphist_output))
        .into_iter()
        .filter_map(|line| classify(line, is_folder))
        .collect()
}

impl Item {
    #[must_use]
    pub(super) fn kind(&self) -> &'static str {
        match self.content {
            Content::Text => "text",
            Content::Color => "color",
            Content::Image(_) => "image",
            Content::Files(_) => "files",
        }
    }

    #[must_use]
    pub(super) fn image(&self) -> Option<&Image> {
        match &self.content {
            Content::Image(image) => Some(image),
            _ => None,
        }
    }

    #[must_use]
    pub(super) fn files(&self) -> &[CopiedFile] {
        match &self.content {
            Content::Files(files) => files,
            _ => &[],
        }
    }

    #[must_use]
    pub(super) fn mime(&self) -> Option<String> {
        match &self.content {
            Content::Image(image) => Some(format!("image/{}", image.format)),
            Content::Files(_) => Some("text/uri-list".into()),
            Content::Text | Content::Color => None,
        }
    }

    #[must_use]
    pub(super) fn has_visual(&self) -> bool {
        match &self.content {
            Content::Image(_) => true,
            Content::Files(files) => {
                matches!(files[0].kind, FileKind::Image | FileKind::Video)
            }
            Content::Text | Content::Color => false,
        }
    }

    #[must_use]
    pub(super) fn cache_name(&self) -> String {
        use std::fmt::Write;
        let digest = Sha1::digest(self.preview.as_bytes());
        let mut hex = String::with_capacity(CACHE_HASH_CHARS);
        for byte in &digest[..CACHE_HASH_CHARS / 2] {
            write!(hex, "{byte:02x}").expect("writing to a String can't fail");
        }
        format!("{}-{hex}.png", self.id)
    }

    #[cfg(test)]
    #[must_use]
    pub(super) fn matches(&self, query: &[String]) -> bool {
        query
            .iter()
            .all(|term| self.haystack.contains(term.as_str()))
    }

    #[must_use]
    pub(super) fn row(&self, home: &str) -> Row {
        match &self.content {
            Content::Color => Row {
                glyph: None,
                title: self.preview.clone(),
                meta: None,
            },
            Content::Image(image) => Row {
                glyph: Some(ICON_IMAGE),
                title: format!(
                    "image · {} · {}×{} · {}",
                    image.format, image.width, image.height, image.size
                ),
                meta: None,
            },
            Content::Files(files) => {
                let first = &files[0];
                let (name, parent) = name_and_parent(&first.path);
                let more = if files.len() > 1 {
                    format!("  +{} more", files.len() - 1)
                } else {
                    String::new()
                };
                Row {
                    glyph: Some(first.kind.glyph()),
                    title: format!("{name}{more}"),
                    meta: Some(format!(
                        "{} · {}",
                        first.kind.name(),
                        xdg::with_tilde(Path::new(&parent), Path::new(home))
                    )),
                }
            }
            Content::Text => Row {
                glyph: Some(ICON_TEXT),
                title: self.preview.clone(),
                meta: None,
            },
        }
    }

    #[must_use]
    pub(super) fn file_paths_json(&self) -> Value {
        match &self.content {
            Content::Files(files) => files.iter().map(|f| f.path.as_str()).collect(),
            _ => Value::Null,
        }
    }

    #[must_use]
    pub(super) fn image_json(&self) -> Option<Value> {
        self.image().map(|image| {
            json!({"fmt": image.format, "w": image.width, "h": image.height, "size": image.size})
        })
    }

    #[must_use]
    pub(super) fn json(&self, home: &str, thumbnail: Option<&str>) -> Value {
        let row = self.row(home);
        let (color, swatch) = match self.content {
            Content::Color => (
                Value::from(self.preview.as_str()),
                Value::from(swatch::swatch(&self.preview)),
            ),
            _ => (Value::Null, Value::Null),
        };
        let first_is_folder = self
            .files()
            .first()
            .is_some_and(|f| f.kind == FileKind::Folder);
        json!({
            "id": self.id, "kind": self.kind(), "preview": self.preview, "haystack": self.haystack,
            "glyph": row.glyph, "title": row.title, "meta": row.meta, "mime": self.mime(),
            "visual": self.has_visual(), "color": color, "swatch": swatch, "image": self.image_json(),
            "files": self.file_paths_json(), "folder": first_is_folder, "thumb": thumbnail,
        })
    }
}
