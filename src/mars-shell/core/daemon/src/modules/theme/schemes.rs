use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use thiserror::Error;
use toml_edit::{DocumentMut, Item, TomlError};

use super::settings_file::ThemeChoice;
use crate::util;
use crate::util::colour::Rgba;
use mars_wallpaper_collections::{
    COLLECTION_FORMS, SCHEME_EXTENSION, recolour_collections, scheme_collections, string_list,
};

pub(super) use mars_wallpaper_collections::{BASE_FILE, schemes_dir};

pub(in crate::modules) const ROLES: [&str; 17] = [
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
pub(super) const ACCENT: &str = "accent";
const DEFAULT_SCHEME: &str = "mars";

#[derive(Debug, Error)]
pub(in crate::modules) enum SchemeError {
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

#[must_use]
pub(in crate::modules) fn source_dir() -> Option<PathBuf> {
    Some(util::repo_dir()?.join("theme"))
}

#[must_use]
pub(in crate::modules) fn is_scheme_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[must_use]
pub(in crate::modules) fn is_role(name: &str) -> bool {
    ROLES.contains(&name)
}

struct Scheme {
    id: String,
    name: String,
    colors: Vec<String>,
    wallpapers: Vec<String>,
    tags: Vec<String>,
    syntax: Map<String, Value>,
}

fn hex_colour(value: &str) -> Option<String> {
    Rgba::from_rrggbb(value).map(|colour| colour.hex().to_ascii_uppercase())
}

pub(super) fn document_at(path: &Path) -> Result<DocumentMut, SchemeError> {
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
        .map(|role| {
            table
                .get(role)
                .and_then(Item::as_str)
                .and_then(hex_colour)
                .ok_or_else(|| wrong(format!("[colors] {role}: a #RRGGBB colour")))
        })
        .collect::<Result<Vec<String>, SchemeError>>()?;
    Ok(Scheme {
        id: id.to_string(),
        name: name.to_string(),
        colors,
        wallpapers,
        tags,
        syntax,
    })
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
        json!({
            "id": self.id,
            "name": self.name,
            "colors": colors,
            "palette": self.colors,
            "wallpapers": self.wallpapers,
            "tags": self.tags,
            "syntax": self.syntax,
        })
    }

    fn colour_of(&self, role: &str) -> Option<&String> {
        let at = ROLES.iter().position(|known| *known == role)?;
        self.colors.get(at)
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
pub(super) fn listing(source: &Path) -> Value {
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
pub(in crate::modules) fn chosen_scheme(source: Option<&Path>, choice: &ThemeChoice) -> String {
    if let Some(scheme) = &choice.scheme {
        return scheme.clone();
    }
    source
        .and_then(|source| base_at(source).ok())
        .and_then(|base| base.default)
        .unwrap_or_else(|| DEFAULT_SCHEME.to_string())
}

#[must_use]
pub(in crate::modules) fn shown_accent(choice: &ThemeChoice) -> String {
    choice
        .accent
        .clone()
        .filter(|accent| accent != ACCENT)
        .unwrap_or_default()
}

#[must_use]
pub(in crate::modules) fn chosen_accent(choice: &ThemeChoice) -> String {
    choice
        .accent
        .clone()
        .filter(|accent| !accent.is_empty())
        .unwrap_or_else(|| ACCENT.to_string())
}

pub(in crate::modules) fn palette_of(
    source: &Path,
    choice: &ThemeChoice,
) -> Result<Vec<String>, SchemeError> {
    let id = chosen_scheme(Some(source), choice);
    if !is_scheme_id(&id) {
        return Err(SchemeError::NotFound(id));
    }
    let path = schemes_dir(source).join(format!("{id}.{SCHEME_EXTENSION}"));
    let scheme = scheme_at(&path)?;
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
mod tests {
    use std::env;

    use super::*;

    const NORD: &str = r##"name = "Nord"
tags = ["cool"]
wallpapers = ["linuxdotexe/nordic-wallpapers"]

[syntax]
keyword = "#81A1C1"
string  = "#a3be8c"

[colors]
bg         = "#2E3440"
bg_alt     = "#3B4252"
surface    = "#434C5E"
overlay    = "#4C566A"
fg         = "#d8dee9"
fg_alt     = "#E5E9F0"
fg_bright  = "#ECEFF4"
teal       = "#8FBCBB"
accent     = "#88C0D0"
accent_alt = "#81A1C1"
accent_dim = "#5E81AC"
comment    = "#7184AA"
red        = "#BF616A"
orange     = "#D08770"
yellow     = "#EBCB8B"
green      = "#A3BE8C"
purple     = "#B48EAD"
"##;

    fn source(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("mars-schemes-{}-{name}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(schemes_dir(&dir)).unwrap();
        fs::write(
            dir.join(BASE_FILE),
            "default = \"nord\"\nrecolour = [\"dharmx/walls\"]\n",
        )
        .unwrap();
        fs::write(schemes_dir(&dir).join("nord.toml"), NORD).unwrap();
        dir
    }

    #[test]
    fn broken_files_are_skipped_and_the_rest_sorted_by_name() {
        let dir = source("listing");
        let ayu = NORD
            .replace("Nord", "ayu Dark")
            .replace("wallpapers = [\"linuxdotexe/nordic-wallpapers\"]\n", "");
        fs::write(schemes_dir(&dir).join("ayu-dark.toml"), ayu).unwrap();
        fs::write(
            schemes_dir(&dir).join("half.toml"),
            "name = \"Half\"\n[colors]\nbg = \"#000000\"\n",
        )
        .unwrap();
        fs::write(schemes_dir(&dir).join("typo.toml"), "name = \"Typo\n").unwrap();
        fs::write(schemes_dir(&dir).join("notes.txt"), "not a scheme").unwrap();
        let listing = listing(&dir);
        let ids: Vec<&str> = listing["schemes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|scheme| scheme["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["ayu-dark", "nord"]);
        assert_eq!(listing["recolour"], json!(["dharmx/walls"]));
        let nord = &listing["schemes"][1];
        assert_eq!(nord["colors"]["fg"], "#D8DEE9");
        assert_eq!(nord["palette"].as_array().unwrap().len(), ROLES.len());
        assert_eq!(nord["palette"][8], "#88C0D0");
        assert_eq!(nord["wallpapers"], json!(["linuxdotexe/nordic-wallpapers"]));
        assert_eq!(listing["schemes"][0]["wallpapers"], json!([]));
        assert_eq!(nord["tags"], json!(["cool"]));
        assert_eq!(
            nord["syntax"],
            json!({"keyword": "#81A1C1", "string": "#A3BE8C"})
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_chosen_accent_takes_the_accent_place_in_the_palette() {
        let dir = source("palette");
        let green = ThemeChoice {
            scheme: None,
            accent: Some("green".into()),
        };
        let palette = palette_of(&dir, &green).unwrap();
        assert_eq!(palette[8], "#A3BE8C");
        assert_eq!(palette[0], "#2E3440");
        let unknown = ThemeChoice {
            scheme: Some("solar".into()),
            accent: None,
        };
        assert!(matches!(
            palette_of(&dir, &unknown),
            Err(SchemeError::NotFound(_))
        ));
        fs::remove_dir_all(&dir).unwrap();
    }
}
