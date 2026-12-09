use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::util::desktop;

pub(crate) const FOLDER: &str = "inode/directory";
pub(super) const BROKEN_LINK: &str = "inode/symlink";
pub(super) const UNKNOWN: &str = "application/octet-stream";
pub(super) const MARKDOWN: &str = "text/markdown";
const NO_GLOBS: &str = "__NOGLOBS__";

#[derive(Clone, Copy)]
struct Weight {
    weight: u32,
    pattern_length: usize,
}

impl Weight {
    fn beats(self, other: Weight) -> bool {
        (self.weight, self.pattern_length) > (other.weight, other.pattern_length)
    }
}

struct Match {
    mime: String,
    weight: Weight,
}

struct Pattern {
    glob: String,
    case_sensitive: bool,
    mime: String,
    weight: Weight,
}

#[derive(Default)]
pub(crate) struct MimeDb {
    literals: HashMap<String, Match>,
    suffixes: HashMap<String, Match>,
    case_sensitive_suffixes: HashMap<String, Match>,
    patterns: Vec<Pattern>,
    aliases: HashMap<String, String>,
    parents: HashMap<String, Vec<String>>,
    folders: Vec<PathBuf>,
}

impl MimeDb {
    #[must_use]
    pub(crate) fn load() -> MimeDb {
        let folders: Vec<PathBuf> = desktop::data_dirs()
            .into_iter()
            .map(|dir| dir.join("mime"))
            .filter(|dir| dir.is_dir())
            .collect();
        MimeDb::from_folders(folders)
    }

    pub(crate) fn from_folders(folders: Vec<PathBuf>) -> MimeDb {
        let mut db = MimeDb::default();
        for folder in &folders {
            if let Ok(text) = fs::read_to_string(folder.join("globs2")) {
                db.add_globs(&text);
            }
            if let Ok(text) = fs::read_to_string(folder.join("aliases")) {
                db.add_aliases(&text);
            }
            if let Ok(text) = fs::read_to_string(folder.join("subclasses")) {
                db.add_parents(&text);
            }
        }
        db.folders = folders;
        db
    }

    fn add_globs(&mut self, text: &str) {
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let mut fields = line.split(':');
            let (Some(weight), Some(mime), Some(glob)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if glob == NO_GLOBS {
                continue;
            }
            let case_sensitive = fields.next().is_some_and(|flags| flags.contains("cs"));
            let weight = Weight {
                weight: weight.parse().unwrap_or_default(),
                pattern_length: glob.len(),
            };
            self.add_glob(glob, case_sensitive, mime, weight);
        }
    }

    fn add_glob(&mut self, glob: &str, case_sensitive: bool, mime: &str, weight: Weight) {
        let has_wildcard = |text: &str| text.contains(['*', '?', '[']);
        let suffix = glob.strip_prefix("*.").filter(|rest| !has_wildcard(rest));
        let (table, key) = match suffix {
            Some(suffix) if case_sensitive => {
                (&mut self.case_sensitive_suffixes, suffix.to_string())
            }
            Some(suffix) => (&mut self.suffixes, suffix.to_lowercase()),
            None if !has_wildcard(glob) && !case_sensitive => {
                (&mut self.literals, glob.to_lowercase())
            }
            None => {
                self.patterns.push(Pattern {
                    glob: if case_sensitive {
                        glob.to_string()
                    } else {
                        glob.to_lowercase()
                    },
                    case_sensitive,
                    mime: mime.to_string(),
                    weight,
                });
                return;
            }
        };
        let earlier_wins = table
            .get(&key)
            .is_some_and(|known| !weight.beats(known.weight));
        if !earlier_wins {
            table.insert(
                key,
                Match {
                    mime: mime.to_string(),
                    weight,
                },
            );
        }
    }

    fn add_aliases(&mut self, text: &str) {
        for (alias, mime) in text.lines().filter_map(|line| line.split_once(' ')) {
            self.aliases
                .entry(alias.to_string())
                .or_insert_with(|| mime.to_string());
        }
    }

    fn add_parents(&mut self, text: &str) {
        for (mime, parent) in text.lines().filter_map(|line| line.split_once(' ')) {
            self.parents
                .entry(mime.to_string())
                .or_default()
                .push(parent.to_string());
        }
    }

    #[must_use]
    pub(crate) fn by_name(&self, name: &str) -> &str {
        let lower = name.to_lowercase();
        if let Some(found) = self.literals.get(&lower) {
            return &found.mime;
        }
        let mut best: Option<&Match> = None;
        for (at, _) in name.match_indices('.') {
            let candidates = [
                self.case_sensitive_suffixes.get(&name[at + 1..]),
                self.suffixes.get(&name[at + 1..].to_lowercase()),
            ];
            for candidate in candidates.into_iter().flatten() {
                if best.is_none_or(|known| candidate.weight.beats(known.weight)) {
                    best = Some(candidate);
                }
            }
        }
        let suffix_match = best.map(|found| (found.mime.as_str(), found.weight));
        let pattern_match = self
            .patterns
            .iter()
            .filter(|pattern| {
                let against = if pattern.case_sensitive { name } else { &lower };
                glob_matches(&pattern.glob, against)
            })
            .map(|pattern| (pattern.mime.as_str(), pattern.weight))
            .reduce(|known, candidate| {
                if candidate.1.beats(known.1) {
                    candidate
                } else {
                    known
                }
            });
        match (suffix_match, pattern_match) {
            (Some(suffix), Some(pattern)) if pattern.1.beats(suffix.1) => pattern.0,
            (Some(suffix), _) => suffix.0,
            (None, Some(pattern)) => pattern.0,
            (None, None) => UNKNOWN,
        }
    }

    #[must_use]
    pub(crate) fn canonical<'db>(&'db self, mime: &'db str) -> &'db str {
        self.aliases.get(mime).map_or(mime, String::as_str)
    }

    #[must_use]
    pub(super) fn is_a(&self, mime: &str, wanted: &str) -> bool {
        let wanted = self.canonical(wanted);
        if let Some(family) = wanted.strip_suffix("/*") {
            return self
                .lineage(mime)
                .iter()
                .any(|known| known.split_once('/').is_some_and(|(top, _)| top == family));
        }
        self.lineage(mime).contains(&wanted)
    }

    pub(crate) fn lineage<'db>(&'db self, mime: &'db str) -> Vec<&'db str> {
        let mut seen = vec![self.canonical(mime)];
        let mut at = 0;
        while at < seen.len() {
            for parent in self.parents.get(seen[at]).into_iter().flatten() {
                if !seen.contains(&parent.as_str()) {
                    seen.push(parent);
                }
            }
            at += 1;
        }
        seen
    }

    #[must_use]
    pub(super) fn kind(&self, mime: &str) -> Kind {
        Kind::of(&self.lineage(mime))
    }

    #[must_use]
    pub(crate) fn is_textual(&self, mime: &str) -> bool {
        let lineage = self.lineage(mime);
        !matches!(
            Kind::of(&lineage),
            Kind::Folder | Kind::Image | Kind::Video | Kind::Audio | Kind::Pdf
        ) && lineage.iter().any(|known| known.starts_with("text/"))
    }

    #[must_use]
    pub(super) fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    #[must_use]
    pub(super) fn description(&self, mime: &str) -> Option<String> {
        let (top, sub) = self.canonical(mime).split_once('/')?;
        self.folders.iter().find_map(|folder| {
            let xml = fs::read_to_string(folder.join(top).join(format!("{sub}.xml"))).ok()?;
            plain_comment(&xml)
        })
    }
}

fn plain_comment(xml: &str) -> Option<String> {
    let start = xml.find("<comment>")? + "<comment>".len();
    let end = start + xml[start..].find("</comment>")?;
    Some(unescape_xml(&xml[start..end]))
}

fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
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

const SPREADSHEETS: &[&str] = &[
    "application/vnd.oasis.opendocument.spreadsheet",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "text/csv",
    "text/tab-separated-values",
];
const SLIDES: &[&str] = &[
    "application/vnd.oasis.opendocument.presentation",
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
];
const DOCUMENTS: &[&str] = &[
    "application/vnd.oasis.opendocument.text",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/rtf",
    "application/epub+zip",
    "application/x-mobipocket-ebook",
    "application/vnd.ms-xpsdocument",
    "image/vnd.djvu",
];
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
    fn of(lineage: &[&str]) -> Kind {
        let any_of = |set: &[&str]| lineage.iter().any(|mime| set.contains(mime));
        let mime = lineage.first().copied().unwrap_or(UNKNOWN);
        let top = mime.split_once('/').map_or(mime, |(top, _)| top);
        if mime == FOLDER {
            return Kind::Folder;
        }
        if mime == "application/pdf" {
            return Kind::Pdf;
        }
        if any_of(SPREADSHEETS) {
            return Kind::Spreadsheet;
        }
        if any_of(SLIDES) {
            return Kind::Slides;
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
    pub(super) fn as_str(self) -> &'static str {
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
    pub(super) fn has_thumbnail(self) -> bool {
        matches!(self, Kind::Image | Kind::Video | Kind::Pdf)
    }
}

#[must_use]
pub(super) fn glob_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    matches_from(&pattern, &name)
}

fn matches_from(pattern: &[char], name: &[char]) -> bool {
    match pattern.first() {
        None => name.is_empty(),
        Some('*') => (0..=name.len()).any(|skip| matches_from(&pattern[1..], &name[skip..])),
        Some(&first) => {
            let Some((&letter, rest)) = name.split_first() else {
                return false;
            };
            let (fits, used) = match first {
                '?' => (true, 1),
                '[' => match class_end(pattern) {
                    Some(end) => (in_class(&pattern[1..end], letter), end + 1),
                    None => (letter == '[', 1),
                },
                _ => (letter == first, 1),
            };
            fits && matches_from(&pattern[used..], rest)
        }
    }
}

fn class_end(pattern: &[char]) -> Option<usize> {
    pattern
        .iter()
        .skip(2)
        .position(|&c| c == ']')
        .map(|at| at + 2)
}

fn in_class(class: &[char], letter: char) -> bool {
    let (negated, class) = match class.split_first() {
        Some(('!' | '^', rest)) => (true, rest),
        _ => (false, class),
    };
    let mut at = 0;
    let mut found = false;
    while at < class.len() {
        if at + 2 < class.len() && class[at + 1] == '-' {
            found |= (class[at]..=class[at + 2]).contains(&letter);
            at += 3;
        } else {
            found |= class[at] == letter;
            at += 1;
        }
    }
    found != negated
}

#[cfg(test)]
mod tests;
