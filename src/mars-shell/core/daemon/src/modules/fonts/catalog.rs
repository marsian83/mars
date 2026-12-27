use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use thiserror::Error;
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, TomlError};

use super::font_kind::FontKind;
use mars_fetch::http::{self, Quoting};

pub(super) const PICKED_FILE_ID: &str = "file";
const RAW_FILES: &str = "https://raw.githubusercontent.com";

#[derive(Debug, Error)]
pub(super) enum CatalogError {
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken { path: PathBuf, source: TomlError },
    #[error("{}: {what}", path.display())]
    Wrong { path: PathBuf, what: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RemoteFile {
    pub url: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Font {
    pub id: String,
    pub family: String,
    easy_to_read: bool,
    files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Catalog {
    repo: String,
    commit: String,
    text: Vec<Font>,
    code: Vec<Font>,
}

impl Font {
    #[must_use]
    pub(super) fn upright_name(&self) -> Option<&str> {
        let first = self.files.first()?;
        first.rsplit('/').next()
    }
}

impl Catalog {
    pub(super) fn read(path: &Path) -> Result<Catalog, CatalogError> {
        let text = fs::read_to_string(path).map_err(|source| CatalogError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let document: DocumentMut = text.parse().map_err(|source| CatalogError::Broken {
            path: path.to_path_buf(),
            source,
        })?;
        catalog_in(&document).map_err(|what| CatalogError::Wrong {
            path: path.to_path_buf(),
            what,
        })
    }

    #[must_use]
    pub(super) fn fonts(&self, kind: FontKind) -> &[Font] {
        match kind {
            FontKind::Text => &self.text,
            FontKind::Code => &self.code,
        }
    }

    #[must_use]
    pub(super) fn font(&self, kind: FontKind, id: &str) -> Option<&Font> {
        self.fonts(kind).iter().find(|font| font.id == id)
    }

    #[must_use]
    pub(super) fn default_font(&self, kind: FontKind) -> Option<&Font> {
        self.fonts(kind).first()
    }

    #[must_use]
    pub(super) fn remote_files(&self, font: &Font) -> Vec<RemoteFile> {
        font.files
            .iter()
            .map(|path| RemoteFile {
                url: format!(
                    "{RAW_FILES}/{}/{}/{}",
                    self.repo,
                    self.commit,
                    http::quote(path, Quoting::Path)
                ),
                name: path.rsplit('/').next().unwrap_or(path).to_string(),
            })
            .collect()
    }

    #[must_use]
    pub(super) fn listing(&self) -> Value {
        let rows = |kind: FontKind| -> Vec<Value> {
            self.fonts(kind)
                .iter()
                .map(|font| {
                    let preview = self
                        .remote_files(font)
                        .into_iter()
                        .next()
                        .map(|file| file.url);
                    json!({"id": font.id, "family": font.family, "preview": preview, "easy_to_read": font.easy_to_read})
                })
                .collect()
        };
        json!({"text": rows(FontKind::Text), "code": rows(FontKind::Code)})
    }
}

fn catalog_in(document: &DocumentMut) -> Result<Catalog, String> {
    let text_of = |key: &str| {
        document
            .get(key)
            .and_then(Item::as_str)
            .map(String::from)
            .ok_or_else(|| format!("no {key}"))
    };
    Ok(Catalog {
        repo: text_of("repo")?,
        commit: text_of("commit")?,
        text: fonts_in(document, FontKind::Text)?,
        code: fonts_in(document, FontKind::Code)?,
    })
}

fn fonts_in(document: &DocumentMut, kind: FontKind) -> Result<Vec<Font>, String> {
    let listed = document
        .get(kind.as_str())
        .and_then(Item::as_array_of_tables)
        .map(ArrayOfTables::iter)
        .ok_or_else(|| format!("no [[{kind}]] fonts"))?;
    let mut ids = BTreeSet::new();
    let mut fonts = Vec::new();
    for (index, table) in listed.enumerate() {
        let font = font_in(table).map_err(|what| format!("{kind} font {index}: {what}"))?;
        if super::yours::is_picked_id(&font.id) || !ids.insert(font.id.clone()) {
            return Err(format!("{kind} font {index}: id {} is taken", font.id));
        }
        fonts.push(font);
    }
    match fonts.first() {
        Some(default) if default.files.is_empty() => Ok(fonts),
        Some(_) => Err(format!(
            "the first {kind} font is the default: it has no files"
        )),
        None => Err(format!("no {kind} fonts")),
    }
}

fn font_in(table: &Table) -> Result<Font, String> {
    let text_of = |key: &str| {
        table
            .get(key)
            .and_then(Item::as_str)
            .filter(|text| !text.is_empty())
            .map(String::from)
            .ok_or_else(|| format!("no {key}"))
    };
    let files = match table.get("files") {
        None => Vec::new(),
        Some(item) => item
            .as_array()
            .and_then(|array| {
                array
                    .iter()
                    .map(|file| file.as_str().map(String::from))
                    .collect::<Option<Vec<String>>>()
            })
            .ok_or("files: a list of paths in the repo")?,
    };
    Ok(Font {
        id: text_of("id")?,
        family: text_of("family")?,
        easy_to_read: table.get("easy_to_read").and_then(Item::as_bool) == Some(true),
        files,
    })
}
