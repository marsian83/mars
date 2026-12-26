use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use thiserror::Error;
use toml_edit::{DocumentMut, Item, Table, TableLike, TomlError};

use super::hex_colour::HexColour;
use mars_fetch::http::{self, Quoting};

const CATALOG_EXTENSION: &str = "toml";
const RAW_FILES: &str = "https://raw.githubusercontent.com";
const REPO_ARCHIVES: &str = "https://codeload.github.com";
const WEB: &str = "https://";
const COMMIT_HEX_DIGITS: usize = 40;
const VENDORED_DRAWINGS: &str = "svg";
const VENDORED_SHAPES: &str = "shapes.toml";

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
pub(super) struct Cards {
    pub arrow: String,
    pub hand: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Recolouring {
    pub fill: HexColour,
    pub outline: HexColour,
    pub ring: HexColour,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ReadySource {
    Release { url: String, path: String },
    InRepo { path: String },
    Local { cursors: PathBuf, imported: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Colour {
    pub id: String,
    pub name: String,
    pub dot: [HexColour; 2],
    pub drawings: Option<String>,
    pub recolouring: Option<Recolouring>,
    pub ready: ReadySource,
    pub cards: Option<Cards>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Vendored {
    pub drawings: PathBuf,
    pub shapes: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PointerTheme {
    pub id: String,
    pub name: String,
    pub author: String,
    pub repo: String,
    pub commit: String,
    pub license: String,
    pub order: i64,
    pub cards: Option<Cards>,
    pub colours: Vec<Colour>,
    pub vendored: Option<Vendored>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Catalog {
    themes: Vec<PointerTheme>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CardSource {
    Vendored(PathBuf),
    InRepo(String),
}

impl PointerTheme {
    #[must_use]
    pub(super) fn colour(&self, id: &str) -> Option<&Colour> {
        self.colours.iter().find(|colour| colour.id == id)
    }

    #[must_use]
    pub(super) fn first_colour(&self) -> &Colour {
        self.colours
            .first()
            .expect("a pointer theme is read only with at least one colour")
    }

    #[must_use]
    pub(super) fn recolouring_colour(&self) -> Option<&Colour> {
        self.colours
            .iter()
            .find(|colour| colour.recolouring.is_some())
    }

    #[must_use]
    pub(super) fn raw_file(&self, path: &str) -> String {
        format!(
            "{RAW_FILES}/{}/{}/{}",
            self.repo,
            self.commit,
            http::quote(path, Quoting::Path)
        )
    }

    #[must_use]
    pub(super) fn repo_archive(&self) -> String {
        format!("{REPO_ARCHIVES}/{}/tar.gz/{}", self.repo, self.commit)
    }

    #[must_use]
    pub(super) fn vendored_file(&self, path: &str) -> Option<PathBuf> {
        let vendored = self.vendored.as_ref()?;
        let mirrored = self.recolouring_colour()?.drawings.as_deref()?;
        let inside = path.strip_prefix(mirrored)?.strip_prefix('/')?;
        Some(vendored.drawings.join(inside))
    }

    #[must_use]
    pub(super) fn card_sources(&self, colour: &Colour) -> Option<[CardSource; 3]> {
        let cards = colour.cards.as_ref().or(self.cards.as_ref())?;
        Some([&cards.arrow, &cards.hand, &cards.text].map(|path| {
            self.vendored_file(path)
                .map_or_else(|| CardSource::InRepo(path.clone()), CardSource::Vendored)
        }))
    }

    fn listing(&self) -> Value {
        let colours: Vec<Value> = self
            .colours
            .iter()
            .map(|colour| {
                json!({
                    "id": colour.id,
                    "name": colour.name,
                    "dot": [colour.dot[0].as_str(), colour.dot[1].as_str()],
                })
            })
            .collect();
        let mut listing = json!({
            "id": self.id,
            "name": self.name,
            "author": self.author,
            "repo": self.repo,
            "license": self.license,
            "colours": colours,
        });
        if let ReadySource::Local { imported, .. } = self.first_colour().ready {
            listing["source"] = json!(if imported { "imported" } else { "installed" });
            listing["revision"] = json!(self.commit);
        }
        listing
    }
}

impl Catalog {
    pub(super) fn include(&mut self, themes: impl IntoIterator<Item = PointerTheme>) {
        self.themes.extend(themes);
    }

    pub(super) fn forget(&mut self, id: &str) {
        self.themes.retain(|theme| theme.id != id);
    }

    #[must_use]
    pub(super) fn read(dir: &Path) -> Catalog {
        let Ok(entries) = fs::read_dir(dir) else {
            log::warn!("no pointer themes in {}", dir.display());
            return Catalog::default();
        };
        let mut themes = Vec::new();
        for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
            let Some(id) = theme_id(&path) else { continue };
            match theme_at(&path, id) {
                Ok(theme) => themes.push(theme),
                Err(error) => log::warn!("skipping a pointer theme: {error}"),
            }
        }
        Catalog::of(themes)
    }

    #[must_use]
    pub(super) fn of(mut themes: Vec<PointerTheme>) -> Catalog {
        themes.sort_by(|one, other| (one.order, &one.id).cmp(&(other.order, &other.id)));
        Catalog { themes }
    }

    #[must_use]
    pub(super) fn theme(&self, id: &str) -> Option<&PointerTheme> {
        self.themes.iter().find(|theme| theme.id == id)
    }

    #[must_use]
    pub(super) fn first(&self) -> Option<&PointerTheme> {
        self.themes.first()
    }

    #[must_use]
    pub(super) fn listing(&self) -> Value {
        Value::Array(self.themes.iter().map(PointerTheme::listing).collect())
    }
}

fn theme_id(path: &Path) -> Option<String> {
    if path.extension()? != CATALOG_EXTENSION || !path.is_file() {
        return None;
    }
    let id = path.file_stem()?.to_str()?;
    let fits = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    fits.then(|| id.to_string())
}

fn theme_at(path: &Path, id: String) -> Result<PointerTheme, CatalogError> {
    let text = fs::read_to_string(path).map_err(|source| CatalogError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let vendored = vendored_beside(path, &id);
    theme_in(&text, id, vendored).map_err(|wrong| match wrong {
        Unreadable::Toml(source) => CatalogError::Broken {
            path: path.to_path_buf(),
            source,
        },
        Unreadable::Wrong(what) => CatalogError::Wrong {
            path: path.to_path_buf(),
            what,
        },
    })
}

fn vendored_beside(path: &Path, id: &str) -> Option<Vendored> {
    let folder = path.parent()?.join(id);
    let vendored = Vendored {
        drawings: folder.join(VENDORED_DRAWINGS),
        shapes: folder.join(VENDORED_SHAPES),
    };
    (vendored.drawings.is_dir() && vendored.shapes.is_file()).then_some(vendored)
}

#[derive(Debug)]
pub(super) enum Unreadable {
    Toml(TomlError),
    Wrong(String),
}

pub(super) fn theme_in(
    text: &str,
    id: String,
    vendored: Option<Vendored>,
) -> Result<PointerTheme, Unreadable> {
    let document: DocumentMut = text.parse().map_err(Unreadable::Toml)?;
    let root = document.as_table();
    let commit = required(root, "commit")?;
    if commit.len() != COMMIT_HEX_DIGITS || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Unreadable::Wrong("commit: 40 hex digits".into()));
    }
    let cards = root
        .get("cards")
        .and_then(Item::as_table_like)
        .map(cards_in)
        .transpose()?;
    let colours = root
        .get("colours")
        .and_then(Item::as_array_of_tables)
        .ok_or_else(|| Unreadable::Wrong("no [[colours]]".into()))?
        .iter()
        .map(colour_in)
        .collect::<Result<Vec<Colour>, Unreadable>>()?;
    if colours.is_empty() {
        return Err(Unreadable::Wrong("no [[colours]]".into()));
    }
    Ok(PointerTheme {
        id,
        name: required(root, "name")?,
        author: required(root, "author")?,
        repo: required(root, "repo")?,
        commit,
        license: required(root, "license")?,
        order: root
            .get("order")
            .and_then(Item::as_integer)
            .ok_or_else(|| Unreadable::Wrong("order: a whole number".into()))?,
        cards,
        colours,
        vendored,
    })
}

fn required(table: &dyn TableLike, key: &str) -> Result<String, Unreadable> {
    table
        .get(key)
        .and_then(Item::as_str)
        .filter(|text| !text.is_empty())
        .map(String::from)
        .ok_or_else(|| Unreadable::Wrong(format!("{key}: text")))
}

fn optional(table: &dyn TableLike, key: &str) -> Option<String> {
    table.get(key).and_then(Item::as_str).map(String::from)
}

fn colour_value(table: &dyn TableLike, key: &str) -> Result<Option<HexColour>, Unreadable> {
    optional(table, key)
        .map(|text| text.parse::<HexColour>())
        .transpose()
        .map_err(|error| Unreadable::Wrong(format!("{key}: {error}")))
}

fn cards_in(table: &dyn TableLike) -> Result<Cards, Unreadable> {
    let card = |key: &str| required(table, key).map_err(|_| card_wanted(key));
    Ok(Cards {
        arrow: card("arrow")?,
        hand: card("hand")?,
        text: card("text")?,
    })
}

fn card_wanted(key: &str) -> Unreadable {
    Unreadable::Wrong(format!("cards.{key}: a path in the repo"))
}

fn colour_in(table: &Table) -> Result<Colour, Unreadable> {
    let id = required(table, "id")?;
    let in_colour = |error: Unreadable| match error {
        Unreadable::Wrong(what) => Unreadable::Wrong(format!("colour {id}: {what}")),
        Unreadable::Toml(source) => Unreadable::Toml(source),
    };
    let dot = dot_in(table).map_err(in_colour)?;
    let recolouring = match (
        colour_value(table, "fill").map_err(in_colour)?,
        colour_value(table, "outline").map_err(in_colour)?,
        colour_value(table, "ring").map_err(in_colour)?,
    ) {
        (Some(fill), Some(outline), ring) => Some(Recolouring {
            ring: ring.unwrap_or_else(|| outline.clone()),
            fill,
            outline,
        }),
        (None, None, None) => None,
        _ => {
            let what = "fill and outline go together, ring only with them";
            return Err(in_colour(Unreadable::Wrong(what.into())));
        }
    };
    let ready_path = required(table, "ready_path").map_err(in_colour)?;
    let ready = match optional(table, "ready") {
        Some(url) if url.starts_with(WEB) => ReadySource::Release {
            url,
            path: ready_path,
        },
        Some(_) => {
            return Err(in_colour(Unreadable::Wrong(
                "ready: an https address".into(),
            )));
        }
        None => ReadySource::InRepo { path: ready_path },
    };
    let cards = table
        .get("cards")
        .and_then(Item::as_table_like)
        .map(cards_in)
        .transpose()
        .map_err(in_colour)?;
    Ok(Colour {
        name: required(table, "name").map_err(in_colour)?,
        dot,
        drawings: optional(table, "svgs"),
        recolouring,
        ready,
        cards,
        id,
    })
}

fn dot_in(table: &dyn TableLike) -> Result<[HexColour; 2], Unreadable> {
    let wanted = || Unreadable::Wrong("dot: [fill, outline] as #RRGGBB".into());
    let listed = table
        .get("dot")
        .and_then(Item::as_array)
        .ok_or_else(wanted)?;
    let colours: Vec<HexColour> = listed
        .iter()
        .map(|value| value.as_str().and_then(|text| text.parse().ok()))
        .collect::<Option<Vec<HexColour>>>()
        .ok_or_else(wanted)?;
    <[HexColour; 2]>::try_from(colours).map_err(|_| wanted())
}
