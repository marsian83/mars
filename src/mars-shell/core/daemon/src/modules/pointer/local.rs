mod archives;
mod watching;

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use mars_fetch::http;
use rustix::fs::OFlags;
use sha1::{Digest, Sha1};

use super::building::MAX_ENTRIES;
use super::catalog::{Catalog, Colour, PointerTheme, ReadySource};
use crate::util::{desktop, xdg};

pub(super) use archives::{Archive, Pending};
pub(super) use watching::Watches;

pub(super) const CURSORS: &str = "cursors";
pub(super) const INDEX: &str = "index.theme";
pub(super) const MAX_INDEX_BYTES: u64 = 128 * 1024;
pub(super) const MAX_NAME_CHARS: usize = 96;
pub(super) const ARROWS: [&str; 2] = ["left_ptr", "default"];

pub(super) struct Collection {
    pub catalog: Catalog,
    pub watches: Watches,
    pub pending: Pending,
}

impl Collection {
    pub(super) async fn read(dir: Option<PathBuf>, imports: PathBuf) -> anyhow::Result<Self> {
        let mut watches = Watches::new()?;
        Ok(tokio::task::spawn_blocking(move || {
            let mut catalog = dir.as_deref().map(Catalog::read).unwrap_or_default();
            catalog.include(installed(&roots(), &mut watches));
            let pending = Pending::read(&imports, &mut catalog);
            Self {
                catalog,
                watches,
                pending,
            }
        })
        .await?)
    }
}

fn roots() -> Vec<PathBuf> {
    let mut dirs = desktop::data_dirs()
        .into_iter()
        .map(|dir| dir.join("icons"));
    dirs.next()
        .into_iter()
        .chain([xdg::home().join(".icons")])
        .chain(dirs)
        .filter(|dir| dir.is_absolute())
        .collect()
}

fn installed(roots: &[PathBuf], watches: &mut Watches) -> Vec<PointerTheme> {
    let mut seen = HashSet::new();
    let mut themes = Vec::new();
    for root in roots {
        watches.root(root);
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(key) = entry.file_name().into_string() else {
                continue;
            };
            if !watching::candidate(&key) || seen.contains(&key) {
                continue;
            }
            let folder = entry.path();
            if !folder.is_dir() {
                continue;
            }
            watches.theme(&folder);
            let cursors = folder.join(CURSORS);
            if !cursors.is_dir() {
                continue;
            }
            watches.cursors(&cursors);
            let Some(revision) = revision(&cursors) else {
                continue;
            };
            let name = name_in(&folder).unwrap_or_else(|| key.clone());
            let id = format!("installed:{key}");
            seen.insert(key);
            themes.push(theme(id, name, cursors, revision, false));
        }
    }
    themes.sort_by_cached_key(|theme| theme.name.to_lowercase());
    themes
}

pub(super) fn inside(path: &Path, folder: &Path) -> bool {
    let Ok(parent) = fs::canonicalize(folder) else {
        return false;
    };
    fs::canonicalize(path).is_ok_and(|target| target.parent() == Some(&parent))
}

fn revision(cursors: &Path) -> Option<String> {
    ARROWS.iter().map(|name| cursors.join(name)).find(|file| {
        file.is_file()
            && inside(file, cursors)
            && regular(file).is_some_and(|mut f| {
                let mut magic = [0; 4];
                f.read_exact(&mut magic).is_ok() && &magic == b"Xcur"
            })
    })?;
    let mut hash = Sha1::new();
    hash.update(cursors.as_os_str().as_encoded_bytes());
    let mut shapes = Vec::new();
    for entry in fs::read_dir(cursors).ok()? {
        if shapes.len() == MAX_ENTRIES {
            return None;
        }
        shapes.push(entry.ok()?.file_name());
    }
    shapes.sort_unstable();
    for name in shapes {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(cursors.join(&name)).ok()?;
        hash.update(name.as_encoded_bytes());
        hash.update(meta.ino().to_le_bytes());
        hash.update(meta.mtime().to_le_bytes());
        hash.update(meta.mtime_nsec().to_le_bytes());
        hash.update(meta.ctime().to_le_bytes());
        hash.update(meta.ctime_nsec().to_le_bytes());
    }
    Some(http::hex(&hash.finalize()))
}

fn regular(path: &Path) -> Option<fs::File> {
    let file = fs::File::options()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits().cast_signed())
        .open(path)
        .ok()?;
    file.metadata().ok()?.is_file().then_some(file)
}

fn name_in(folder: &Path) -> Option<String> {
    let mut text = String::new();
    regular(&folder.join(INDEX))?
        .take(MAX_INDEX_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    display_name(&text)
}

pub(super) fn display_name(text: &str) -> Option<String> {
    let mut icon_theme = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            icon_theme = line == "[Icon Theme]";
        } else if icon_theme
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "Name"
        {
            let name = value.trim();
            if !name.is_empty() && !name.chars().any(char::is_control) {
                return Some(name.chars().take(MAX_NAME_CHARS).collect());
            }
        }
    }
    None
}

fn theme(
    id: String,
    name: String,
    cursors: PathBuf,
    commit: String,
    imported: bool,
) -> PointerTheme {
    let colour = Colour {
        id: "original".into(),
        name: "Original".into(),
        dot: ["#000000", "#FFFFFF"].map(|value| value.parse().expect("a hex colour")),
        drawings: None,
        recolouring: None,
        ready: ReadySource::Local { cursors, imported },
        cards: None,
    };
    PointerTheme {
        id,
        name,
        commit,
        author: String::new(),
        repo: String::new(),
        license: String::new(),
        order: i64::MAX,
        cards: None,
        colours: vec![colour],
        vendored: None,
    }
}
