use std::fs;
use std::path::{Path, PathBuf};

use super::theme_cache::{self, CachedImage};
use crate::util::desktop;
use crate::util::xdg;

const WANTED_PIXELS: u32 = 128;
const SMALLEST_USABLE_PNG_PIXELS: u32 = 64;
const DEFAULT_THEME: &str = "Adwaita";
const FALLBACK_THEME: &str = "hicolor";
const THEME_SETTING: &str = "gtk-icon-theme-name";
const SCALABLE: &str = "scalable";
const SCALE_MARK: char = '@';
const SIZE_SEPARATOR: char = 'x';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Png,
    Svg,
}

#[derive(Debug)]
struct Candidate {
    path: PathBuf,
    format: Format,
    pixels: u32,
}

pub(super) struct IconFolders {
    theme: String,
    icon_dirs: Vec<PathBuf>,
    pixmap_dirs: Vec<PathBuf>,
    use_caches: bool,
}

impl IconFolders {
    #[must_use]
    pub(super) fn of_user() -> IconFolders {
        let mut icon_dirs = vec![xdg::home().join(".icons"), xdg::data().join("icons")];
        icon_dirs.extend(
            desktop::data_dirs()
                .into_iter()
                .map(|dir| dir.join("icons")),
        );
        let pixmap_dirs = desktop::data_dirs()
            .into_iter()
            .map(|dir| dir.join("pixmaps"))
            .collect();
        IconFolders {
            theme: configured_theme(),
            icon_dirs,
            pixmap_dirs,
            use_caches: true,
        }
    }

    #[must_use]
    pub(super) fn file_for(&self, icon: &str) -> Option<PathBuf> {
        if icon.starts_with('/') {
            return Path::new(icon).is_file().then(|| PathBuf::from(icon));
        }
        for theme in self.theme_chain() {
            if let Some(best) = best_of(self.candidates_in_theme(&theme, icon)) {
                return Some(best);
            }
        }
        let pixmaps = self
            .pixmap_dirs
            .iter()
            .flat_map(|dir| flat_candidates(dir, icon))
            .collect();
        best_of(pixmaps)
    }

    fn theme_chain(&self) -> Vec<String> {
        let mut chain = Vec::new();
        let mut waiting = vec![self.theme.clone()];
        while let Some(theme) = waiting.pop() {
            if chain.contains(&theme) {
                continue;
            }
            waiting.extend(self.inherited_by(&theme).into_iter().rev());
            chain.push(theme);
        }
        if !chain.iter().any(|theme| theme == FALLBACK_THEME) {
            chain.push(FALLBACK_THEME.to_string());
        }
        chain
    }

    fn inherited_by(&self, theme: &str) -> Vec<String> {
        self.icon_dirs
            .iter()
            .find_map(|dir| fs::read_to_string(dir.join(theme).join("index.theme")).ok())
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("Inherits=").map(String::from))
            })
            .map(|list| {
                list.split(',')
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn candidates_in_theme(&self, theme: &str, icon: &str) -> Vec<Candidate> {
        let mut found = Vec::new();
        for dir in &self.icon_dirs {
            let theme_dir = dir.join(theme);
            let cache = self
                .use_caches
                .then(|| theme_cache::fresh_cache_of(&theme_dir))
                .flatten();
            let candidates = match cache {
                Some(cache) => cached_candidates(&theme_dir, &cache.images_of(icon), icon),
                None => walked_candidates(&theme_dir, icon),
            };
            found.extend(candidates);
        }
        found
    }
}

fn walked_candidates(theme_dir: &Path, icon: &str) -> Vec<Candidate> {
    let mut found = Vec::new();
    for first in subfolders(theme_dir) {
        match size_of(&first) {
            Some(size) => {
                for context in subfolders(&first) {
                    found.extend(file_candidates(&context, icon, size));
                }
            }
            None => {
                for second in subfolders(&first) {
                    if let Some(size) = size_of(&second) {
                        found.extend(file_candidates(&second, icon, size));
                    }
                }
            }
        }
    }
    found
}

fn cached_candidates(theme_dir: &Path, images: &[CachedImage], icon: &str) -> Vec<Candidate> {
    let mut found = Vec::new();
    for image in images {
        let mut parts = image.directory.split('/');
        let (Some(first), Some(second), None) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let ((Some(size), _) | (None, Some(size))) = (folder_size(first), folder_size(second))
        else {
            continue;
        };
        let folder = theme_dir.join(image.directory);
        found.extend(listed_candidates(&folder, icon, size, image));
    }
    found
}

fn listed_candidates(
    folder: &Path,
    icon: &str,
    size: FolderSize,
    image: &CachedImage,
) -> Vec<Candidate> {
    let mut found = Vec::new();
    if let (FolderSize::Pixels(pixels), true) = (size, image.png) {
        found.push(Candidate {
            path: folder.join(format!("{icon}.png")),
            format: Format::Png,
            pixels,
        });
    }
    if image.svg {
        found.push(Candidate {
            path: folder.join(format!("{icon}.svg")),
            format: Format::Svg,
            pixels: pixels_of_vector(size),
        });
    }
    found
}

fn configured_theme() -> String {
    let settings = xdg::config().join("gtk-4.0").join("settings.ini");
    fs::read_to_string(settings)
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == THEME_SETTING).then(|| value.trim().to_string())
            })
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| DEFAULT_THEME.to_string())
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

#[derive(Clone, Copy)]
enum FolderSize {
    Pixels(u32),
    Scalable,
}

fn size_of(folder: &Path) -> Option<FolderSize> {
    folder_size(folder.file_name()?.to_str()?)
}

fn folder_size(name: &str) -> Option<FolderSize> {
    if name == SCALABLE {
        return Some(FolderSize::Scalable);
    }
    let (size, scale) = match name.split_once(SCALE_MARK) {
        Some((size, scale)) => (size, scale.parse::<u32>().ok()?),
        None => (name, 1),
    };
    let side = size.split(SIZE_SEPARATOR).next()?.parse::<u32>().ok()?;
    Some(FolderSize::Pixels(side * scale))
}

fn file_candidates(folder: &Path, icon: &str, size: FolderSize) -> Vec<Candidate> {
    let mut found = Vec::new();
    let png = folder.join(format!("{icon}.png"));
    if let (FolderSize::Pixels(pixels), true) = (size, png.is_file()) {
        found.push(Candidate {
            path: png,
            format: Format::Png,
            pixels,
        });
    }
    let svg = folder.join(format!("{icon}.svg"));
    if svg.is_file() {
        found.push(Candidate {
            path: svg,
            format: Format::Svg,
            pixels: pixels_of_vector(size),
        });
    }
    found
}

fn pixels_of_vector(size: FolderSize) -> u32 {
    match size {
        FolderSize::Pixels(pixels) => pixels,
        FolderSize::Scalable => u32::MAX,
    }
}

fn flat_candidates(folder: &Path, icon: &str) -> Vec<Candidate> {
    let mut found = Vec::new();
    for (extension, format) in [("png", Format::Png), ("svg", Format::Svg)] {
        let path = folder.join(format!("{icon}.{extension}"));
        if path.is_file() {
            found.push(Candidate {
                path,
                format,
                pixels: WANTED_PIXELS,
            });
        }
    }
    found
}

fn best_of(candidates: Vec<Candidate>) -> Option<PathBuf> {
    let (pngs, svgs): (Vec<Candidate>, Vec<Candidate>) = candidates
        .into_iter()
        .partition(|candidate| candidate.format == Format::Png);
    let closest_png = pngs.into_iter().min_by_key(|png| {
        if png.pixels >= WANTED_PIXELS {
            (0, png.pixels)
        } else {
            (1, WANTED_PIXELS - png.pixels)
        }
    });
    let any_svg = svgs.into_iter().next();
    match (closest_png, any_svg) {
        (Some(png), _) if png.pixels >= SMALLEST_USABLE_PNG_PIXELS => Some(png.path),
        (_, Some(svg)) => Some(svg.path),
        (Some(png), None) => Some(png.path),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests;
