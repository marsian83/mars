use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

mod documents;
mod glob;
mod kind;
mod loader;

use loader::{Match, Pattern};

pub(super) use glob::glob_matches;
pub use kind::Kind;

pub const FOLDER: &str = "inode/directory";
pub(super) const BROKEN_LINK: &str = "inode/symlink";
pub(super) const UNKNOWN: &str = "application/octet-stream";
pub(super) const MARKDOWN: &str = "text/markdown";

#[derive(Default)]
pub struct MimeDb {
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
    pub fn by_name(&self, name: &str) -> &str {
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
    pub fn canonical<'db>(&'db self, mime: &'db str) -> &'db str {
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

    #[must_use]
    pub fn lineage<'db>(&'db self, mime: &'db str) -> Vec<&'db str> {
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
    pub fn opening_lineage<'db>(&'db self, mime: &'db str) -> Vec<&'db str> {
        let lineage = self.lineage(mime);
        if self.document_kind(mime).is_none() {
            return lineage;
        }
        lineage
            .into_iter()
            .filter(|known| !documents::GENERIC_PARENTS.contains(known))
            .collect()
    }

    #[must_use]
    pub fn document_kind(&self, mime: &str) -> Option<Kind> {
        documents::document_kind(self.canonical(mime))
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
    pub fn description(&self, mime: &str) -> Option<String> {
        let (top, sub) = self.canonical(mime).split_once('/')?;
        if !is_type_token(top) || !is_type_token(sub) {
            return None;
        }
        self.folders.iter().find_map(|folder| {
            let xml = fs::read_to_string(folder.join(top).join(format!("{sub}.xml"))).ok()?;
            plain_comment(&xml)
        })
    }
}

fn is_type_token(part: &str) -> bool {
    part.starts_with(|c: char| c.is_ascii_alphanumeric())
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$&-^_.+".contains(c))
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

#[cfg(test)]
mod tests;
