use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use thiserror::Error;
use toml_edit::{DocumentMut, Item, Table, TomlError};

use super::settings_file::ThemeChoice;
use crate::util::colour::Rgba;
use mars_wallpaper_collections::{
    COLLECTION_FORMS, SCHEME_EXTENSION, recolour_collections, scheme_collections, string_list,
};

pub use mars_wallpaper_collections::{BASE_FILE, schemes_dir};

const SOURCE_FOLDER: &str = "theme";

pub const ROLES: [&str; 17] = [
    "bg",
    "bg_alt",
    "surface",
    "overlay",
    "fg",
    "fg_alt",
    "fg_bright",
    "teal",
    "accent",
    "accent_alt",
    "accent_dim",
    "comment",
    "red",
    "orange",
    "yellow",
    "green",
    "purple",
];
const SYNTAX_ROLES: [&str; 7] = [
    "keyword",
    "function",
    "string",
    "number",
    "type",
    "operator",
    "parameter",
];
pub const ACCENT: &str = "accent";
const DEFAULT_SCHEME: &str = "mars";

#[derive(Debug, Error)]
pub enum SchemeError {
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken { path: PathBuf, source: TomlError },
    #[error("{}: {what}", path.display())]
    Wrong { path: PathBuf, what: String },
    #[error("no scheme {0}")]
    NotFound(String),
    #[error("{0} isn't a colour role")]
    UnknownRole(String),
}

pub const SCHEMES_TOPIC: &str = "theme.schemes";

#[must_use]
pub fn source_dir() -> Option<PathBuf> {
    Some(mars_prefix::share().join(SOURCE_FOLDER)).filter(|folder| folder.is_dir())
}

#[must_use]
pub fn is_scheme_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

struct Accent {
    role: String,
    name: String,
    colour: String,
}

struct Scheme {
    id: String,
    name: String,
    colors: Vec<String>,
    accents: Vec<Accent>,
    wallpapers: Vec<String>,
    tags: Vec<String>,
    syntax: Map<String, Value>,
}

fn hex_colour(value: &str) -> Option<String> {
    Rgba::from_rrggbb(value).map(|colour| colour.hex().to_ascii_uppercase())
}

pub fn document_at(path: &Path) -> Result<DocumentMut, SchemeError> {
    let text = fs::read_to_string(path).map_err(|source| match source.kind() {
        io::ErrorKind::NotFound => SchemeError::NotFound(path.display().to_string()),
        _ => SchemeError::Io {
            path: path.to_path_buf(),
            source,
        },
    })?;
    text.parse().map_err(|source| SchemeError::Broken {
        path: path.to_path_buf(),
        source,
    })
}

fn scheme_at(path: &Path) -> Result<Scheme, SchemeError> {
    let wrong = |what: String| SchemeError::Wrong {
        path: path.to_path_buf(),
        what,
    };
    let id = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| is_scheme_id(stem))
        .ok_or_else(|| wrong("the file name isn't a scheme id".into()))?;
    let document = document_at(path)?;
    let name = document
        .get("name")
        .and_then(Item::as_str)
        .ok_or_else(|| wrong("name: a string".into()))?;
    let wallpapers = scheme_collections(&document)
        .ok_or_else(|| wrong(format!("wallpapers: a list of {COLLECTION_FORMS}")))?;
    let tags =
        string_list(document.get("tags")).ok_or_else(|| wrong("tags: a list of words".into()))?;
    let syntax = syntax_of(document.get("syntax")).map_err(wrong)?;
    let table = document
        .get("colors")
        .and_then(Item::as_table)
        .ok_or_else(|| wrong("[colors] is missing".into()))?;
    let colors = ROLES
        .iter()
        .map(|role| colour_in(table, role).map_err(wrong))
        .collect::<Result<Vec<_>, _>>()?;
    let accents = accents_of(document.get("accents"), table).map_err(wrong)?;
    Ok(Scheme {
        id: id.to_string(),
        name: name.to_string(),
        colors,
        accents,
        wallpapers,
        tags,
        syntax,
    })
}

fn colour_in(table: &Table, role: &str) -> Result<String, String> {
    table
        .get(role)
        .and_then(Item::as_str)
        .and_then(hex_colour)
        .ok_or_else(|| format!("[colors] {role}: a #RRGGBB colour"))
}

fn accents_of(item: Option<&Item>, colors: &Table) -> Result<Vec<Accent>, String> {
    let Some(item) = item else {
        return Ok(Vec::new());
    };
    let table = item.as_table().ok_or("[accents] isn't a table")?;
    let mut accents = Vec::new();
    for (role, value) in table {
        let name = value
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| format!("[accents] {role}: a name"))?;
        if role == ACCENT {
            return Err(format!(
                "[accents] {role:?} is reserved for the scheme's own accent"
            ));
        }
        if role.is_empty() || !role.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("[accents] {role:?} isn't a colour name"));
        }
        accents.push(Accent {
            role: role.to_string(),
            name: name.to_string(),
            colour: colour_in(colors, role)?,
        });
    }
    Ok(accents)
}

fn syntax_of(item: Option<&Item>) -> Result<Map<String, Value>, String> {
    let Some(item) = item else {
        return Ok(Map::new());
    };
    let table = item.as_table().ok_or("[syntax] isn't a table")?;
    let mut syntax = Map::new();
    for role in SYNTAX_ROLES {
        let Some(value) = table.get(role) else {
            continue;
        };
        let colour = value
            .as_str()
            .and_then(hex_colour)
            .ok_or_else(|| format!("[syntax] {role}: a #RRGGBB colour"))?;
        syntax.insert(role.to_string(), json!(colour));
    }
    Ok(syntax)
}

impl Scheme {
    fn to_json(&self) -> Value {
        let colors: Map<String, Value> = ROLES
            .iter()
            .zip(&self.colors)
            .map(|(role, colour)| ((*role).to_string(), json!(colour)))
            .collect();
        let accents: Vec<Value> = self
            .accents
            .iter()
            .map(
                |accent| json!({"role": accent.role, "name": accent.name, "colour": accent.colour}),
            )
            .collect();
        json!({
            "id": self.id,
            "name": self.name,
            "colors": colors,
            "accents": accents,
            "palette": self.colors,
            "wallpapers": self.wallpapers,
            "tags": self.tags,
            "syntax": self.syntax,
        })
    }

    fn colour_of(&self, role: &str) -> Option<&String> {
        if let Some(at) = ROLES.iter().position(|known| *known == role) {
            return self.colors.get(at);
        }
        self.accents
            .iter()
            .find(|accent| accent.role == role)
            .map(|accent| &accent.colour)
    }
}

struct Base {
    default: Option<String>,
    recolour: Vec<String>,
}

fn base_at(source: &Path) -> Result<Base, SchemeError> {
    let path = source.join(BASE_FILE);
    let document = document_at(&path)?;
    let recolour = recolour_collections(&document).ok_or_else(|| SchemeError::Wrong {
        path: path.clone(),
        what: format!("recolour: a list of {COLLECTION_FORMS}"),
    })?;
    Ok(Base {
        default: document
            .get("default")
            .and_then(Item::as_str)
            .map(String::from),
        recolour,
    })
}

fn scheme_files(source: &Path) -> Vec<PathBuf> {
    mars_wallpaper_collections::scheme_files(source).unwrap_or_else(|error| {
        log::warn!("{}: {error}", schemes_dir(source).display());
        Vec::new()
    })
}

#[must_use]
pub fn listing(source: &Path) -> Value {
    let mut schemes: Vec<Scheme> = scheme_files(source)
        .iter()
        .filter_map(|path| {
            scheme_at(path)
                .inspect_err(|error| log::warn!("scheme skipped: {error}"))
                .ok()
        })
        .collect();
    schemes.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });
    let recolour = base_at(source)
        .inspect_err(|error| log::warn!("{error}"))
        .map(|base| base.recolour)
        .unwrap_or_default();
    let schemes: Vec<Value> = schemes
        .iter()
        .map(|scheme| {
            let mut listed = scheme.to_json();
            if let Some(ansi) = super::rendering::ansi(source, &scheme.id) {
                listed["ansi"] = json!(ansi);
            }
            listed
        })
        .collect();
    json!({"schemes": schemes, "recolour": recolour})
}

#[must_use]
pub fn chosen_scheme(source: Option<&Path>, choice: &ThemeChoice) -> String {
    if let Some(scheme) = &choice.scheme {
        return scheme.clone();
    }
    source
        .and_then(|source| base_at(source).ok())
        .and_then(|base| base.default)
        .unwrap_or_else(|| DEFAULT_SCHEME.to_string())
}

#[must_use]
pub fn shown_accent(choice: &ThemeChoice) -> String {
    choice
        .accent
        .clone()
        .filter(|accent| accent != ACCENT)
        .unwrap_or_default()
}

#[must_use]
pub fn chosen_accent(choice: &ThemeChoice) -> String {
    choice
        .accent
        .clone()
        .filter(|accent| !accent.is_empty())
        .unwrap_or_else(|| ACCENT.to_string())
}

#[must_use]
pub fn default_wallpaper(source: &Path, id: &str) -> Option<String> {
    if !is_scheme_id(id) {
        return None;
    }
    document_at(&scheme_file(source, id))
        .ok()?
        .get("default_wallpaper")
        .and_then(Item::as_str)
        .map(String::from)
}

fn scheme_file(source: &Path, id: &str) -> PathBuf {
    schemes_dir(source).join(format!("{id}.{SCHEME_EXTENSION}"))
}

pub fn palette_of(source: &Path, choice: &ThemeChoice) -> Result<Vec<String>, SchemeError> {
    let id = chosen_scheme(Some(source), choice);
    if !is_scheme_id(&id) {
        return Err(SchemeError::NotFound(id));
    }
    let scheme = scheme_at(&scheme_file(source, &id))?;
    let accent = chosen_accent(choice);
    let accent_colour = scheme
        .colour_of(&accent)
        .ok_or(SchemeError::UnknownRole(accent))?
        .clone();
    let mut palette = scheme.colors;
    let at = ROLES
        .iter()
        .position(|role| *role == ACCENT)
        .expect("accent is a role");
    palette[at] = accent_colour;
    Ok(palette)
}

#[cfg(test)]
mod tests;
