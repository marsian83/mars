use std::collections::BTreeMap;
use std::fs;
use std::iter;
use std::path::{Path, PathBuf};
use std::time::Duration;

use toml_edit::{DocumentMut, Item, Table};

use super::build_error::BuildError;
use super::spot::Spot;
use super::xcursor::{self, CursorImage, read_xcursor};

pub(in crate::modules::pointer) const MAX_ENTRIES: usize = 2048;
pub(in crate::modules::pointer) const MAX_THEME_BYTES: u64 = 128 * 1024 * 1024;
const MAX_IMAGES: usize = 16_384;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::modules::pointer) enum ReadyMade {
    Xcursors(PathBuf),
    Shapes(PathBuf),
}

pub(super) struct ReadyShape {
    pub name: String,
    pub aliases: Vec<String>,
    pub spot: Spot,
    pub delays: Vec<Duration>,
    pub bitmaps: BTreeMap<u32, Vec<CursorImage>>,
}

#[derive(Default)]
struct XcursorFolder {
    shape_files: Vec<String>,
    aliases: BTreeMap<String, Vec<String>>,
}

impl ReadyMade {
    pub(super) fn shapes(&self) -> Result<Vec<ReadyShape>, BuildError> {
        let (shapes, source) = match self {
            ReadyMade::Xcursors(folder) => (xcursor_shapes(folder)?, folder),
            ReadyMade::Shapes(file) => (listed_shapes(file)?, file),
        };
        if shapes.is_empty() {
            return Err(BuildError::NoShapes {
                folder: source.clone(),
            });
        }
        Ok(shapes)
    }
}

impl ReadyShape {
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        iter::once(self.name.as_str()).chain(self.aliases.iter().map(String::as_str))
    }

    #[must_use]
    pub(super) fn frame_count(&self) -> usize {
        self.delays.len()
    }

    #[must_use]
    pub(super) fn largest_bitmaps(&self) -> Option<&[CursorImage]> {
        self.bitmaps.values().next_back().map(Vec::as_slice)
    }

    #[must_use]
    pub(super) fn bitmaps_nearest(&self, nominal: u32) -> Option<&[CursorImage]> {
        self.bitmaps
            .range(nominal..)
            .next()
            .or_else(|| self.bitmaps.iter().next_back())
            .map(|(_, images)| images.as_slice())
    }
}

impl XcursorFolder {
    fn read(folder: &Path) -> Result<XcursorFolder, BuildError> {
        let mut listing = XcursorFolder::default();
        let entries = fs::read_dir(folder).map_err(BuildError::io("listing", folder))?;
        let canonical = fs::canonicalize(folder).map_err(BuildError::io("reading", folder))?;
        let mut remaining = MAX_THEME_BYTES;
        for (index, entry) in entries.enumerate() {
            if index >= MAX_ENTRIES {
                return Err(BuildError::TooLarge);
            }
            let entry = entry.map_err(BuildError::io("listing", folder))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if !is_shape_name(&name) {
                return Err(BuildError::BadShapeName);
            }
            let kind = entry
                .file_type()
                .map_err(BuildError::io("reading", &entry.path()))?;
            if kind.is_file() {
                let info = entry
                    .metadata()
                    .map_err(BuildError::io("reading", &entry.path()))?;
                remaining = remaining
                    .checked_sub(info.len())
                    .ok_or(BuildError::TooLarge)?;
                listing.shape_files.push(name);
                continue;
            }
            let Some(target) = kind
                .is_symlink()
                .then(|| link_target(&entry.path(), &canonical))
                .flatten()
            else {
                continue;
            };
            listing.aliases.entry(target).or_default().push(name);
        }
        listing.shape_files.sort();
        for aliases in listing.aliases.values_mut() {
            aliases.sort();
        }
        Ok(listing)
    }
}

pub(in crate::modules::pointer) fn is_shape_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn link_target(link: &Path, folder: &Path) -> Option<String> {
    let target = xcursor::sibling(link, folder).ok()?;
    target.file_name()?.to_str().map(String::from)
}

fn xcursor_shapes(folder: &Path) -> Result<Vec<ReadyShape>, BuildError> {
    let mut listing = XcursorFolder::read(folder)?;
    let mut shapes = Vec::with_capacity(listing.shape_files.len());
    let mut bytes = 0;
    let mut count = 0;
    for name in listing.shape_files {
        let aliases = listing.aliases.remove(&name).unwrap_or_default();
        let shape = xcursor_shape(folder, name, aliases)?;
        for image in shape.bitmaps.values().flatten() {
            bytes += image.pixels.data().len() as u64;
            count += 1;
        }
        if bytes > MAX_THEME_BYTES || count > MAX_IMAGES {
            return Err(BuildError::TooLarge);
        }
        shapes.push(shape);
    }
    Ok(shapes)
}

fn xcursor_shape(
    folder: &Path,
    name: String,
    aliases: Vec<String>,
) -> Result<ReadyShape, BuildError> {
    let mut bitmaps: BTreeMap<u32, Vec<CursorImage>> = BTreeMap::new();
    for image in read_xcursor(&folder.join(&name))? {
        bitmaps.entry(image.nominal).or_default().push(image);
    }
    let largest = bitmaps
        .values()
        .next_back()
        .expect("read_xcursor gives at least one image");
    let first = &largest[0];
    let spot = Spot::of(first.spot, first.width(), first.height());
    let delays = largest.iter().map(|image| image.delay).collect();
    Ok(ReadyShape {
        name,
        aliases,
        spot,
        delays,
        bitmaps,
    })
}

fn listed_shapes(file: &Path) -> Result<Vec<ReadyShape>, BuildError> {
    let text = fs::read_to_string(file).map_err(BuildError::io("reading", file))?;
    let document: DocumentMut = text.parse().map_err(|source| BuildError::ShapesBroken {
        path: file.to_path_buf(),
        source,
    })?;
    document
        .iter()
        .map(|(name, item)| listed_shape(file, name, item))
        .collect()
}

fn listed_shape(file: &Path, name: &str, item: &Item) -> Result<ReadyShape, BuildError> {
    let wrong = |field: &'static str| BuildError::ShapeWrong {
        path: file.to_path_buf(),
        shape: name.to_string(),
        field,
    };
    let table = item.as_table().ok_or_else(|| wrong("table"))?;
    let spot = listed_spot(table).ok_or_else(|| wrong("spot"))?;
    let frames = table
        .get("frames")
        .and_then(Item::as_integer)
        .and_then(|frames| usize::try_from(frames).ok())
        .filter(|frames| *frames >= 1)
        .ok_or_else(|| wrong("frames"))?;
    let delay_ms = match table.get("delay_ms") {
        None => 0,
        Some(delay) => delay
            .as_integer()
            .and_then(|delay| u64::try_from(delay).ok())
            .ok_or_else(|| wrong("delay_ms"))?,
    };
    let aliases = match table.get("aliases") {
        None => Vec::new(),
        Some(aliases) => listed_aliases(aliases).ok_or_else(|| wrong("aliases"))?,
    };
    Ok(ReadyShape {
        name: name.to_string(),
        aliases,
        spot,
        delays: vec![Duration::from_millis(delay_ms); frames],
        bitmaps: BTreeMap::new(),
    })
}

fn listed_spot(table: &Table) -> Option<Spot> {
    let fractions: Vec<f64> = table
        .get("spot")?
        .as_array()?
        .iter()
        .map(|fraction| {
            fraction
                .as_float()
                .or_else(|| fraction.as_integer().map(|whole| whole as f64))
        })
        .collect::<Option<_>>()?;
    let [x, y] = fractions.as_slice() else {
        return None;
    };
    Some(Spot { x: *x, y: *y })
}

fn listed_aliases(item: &Item) -> Option<Vec<String>> {
    item.as_array()?
        .iter()
        .map(|alias| alias.as_str().map(String::from))
        .collect()
}
