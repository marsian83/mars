use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{self as unix_fs, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::str;

use rustix::fs::OFlags;
use thiserror::Error;

use super::super::building::{self, MAX_ENTRIES, MAX_SHAPE_BYTES, MAX_THEME_BYTES};
use super::super::local::{self, ARROWS, CURSORS, INDEX, MAX_INDEX_BYTES, MAX_NAME_CHARS};
use crate::util::dynamic_library::LoadError;
use crate::util::libarchive::{ArchiveError, EntryKind, Header, Libarchive, Reader};

const FORMAT_FAMILY: i32 = 0xff_0000;
const TAR: i32 = 0x3_0000;
const ZIP: i32 = 0x5_0000;
const MAX_ARCHIVE_BYTES: u64 = 96 * 1024 * 1024;
const MAX_PATH_BYTES: usize = 4096;

#[derive(Debug, Error)]
pub(super) enum Refusal {
    #[error("Choose a ZIP or tar archive containing one Linux pointer theme.")]
    Format,
    #[error("Couldn't read the archive. {0}")]
    Archive(#[from] ArchiveError),
    #[error("Couldn't open archives. {0}")]
    Library(#[from] LoadError),
    #[error("Couldn't unpack the pointer theme. {0}")]
    Io(#[from] io::Error),
    #[error("The pointer theme is too large.")]
    TooLarge,
    #[error("Choose an archive containing only one pointer theme.")]
    Several,
    #[error("The archive contains an unsafe path, a duplicate file or an invalid link.")]
    Unsafe,
    #[error("Choose a Linux pointer theme with an Xcursor arrow in its cursors folder.")]
    NoArrow,
    #[error("The pointer shape {0} isn't a valid Xcursor file.")]
    NotXcursor(String),
}

#[derive(Default)]
struct Theme {
    root: Option<PathBuf>,
    names: HashMap<PathBuf, String>,
    shapes: HashSet<String>,
    links: Vec<PathBuf>,
}

pub(super) fn unpack(archive: &Path, target: &Path) -> Result<String, Refusal> {
    let file = File::options()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits().cast_signed())
        .open(archive)?;
    let info = file.metadata()?;
    if !info.is_file() {
        return Err(Refusal::Format);
    }
    if info.len() > MAX_ARCHIVE_BYTES {
        return Err(Refusal::TooLarge);
    }
    let source = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .expect("a numeric descriptor has no NUL");
    let lib = Libarchive::load()?;
    let mut reader = Reader::open(&lib, &source, None)?;
    let cursors = target.join(CURSORS);
    fs::create_dir(&cursors)?;
    let mut theme = Theme::default();
    let mut remaining = MAX_THEME_BYTES;
    let mut count = 0;
    while let Some(header) = reader.next()? {
        if header.encrypted || !matches!(reader.format_code() & FORMAT_FAMILY, ZIP | TAR) {
            return Err(Refusal::Format);
        }
        count += 1;
        if count > MAX_ENTRIES {
            return Err(Refusal::TooLarge);
        }
        let size = header.size.unwrap_or_default();
        remaining = remaining.checked_sub(size).ok_or(Refusal::TooLarge)?;
        theme.add(&header, &mut reader, &cursors, size)?;
    }
    theme.finish(archive, target)
}

impl Theme {
    fn add(
        &mut self,
        header: &Header,
        reader: &mut Reader<'_>,
        cursors: &Path,
        size: u64,
    ) -> Result<(), Refusal> {
        let path = relative(&header.name)?;
        if header.kind == EntryKind::Folder {
            return Ok(());
        }
        let name = path
            .file_name()
            .and_then(|part| part.to_str())
            .ok_or(Refusal::Unsafe)?;
        let parent = path.parent().ok_or(Refusal::Unsafe)?;
        if !parent.ends_with(CURSORS) {
            if name == INDEX && header.kind == EntryKind::File {
                let bytes = contents(reader, size, MAX_INDEX_BYTES)?;
                let text = str::from_utf8(&bytes).map_err(|_| Refusal::Format)?;
                if let Some(label) = local::display_name(text)
                    && self.names.insert(parent.to_owned(), label).is_some()
                {
                    return Err(Refusal::Unsafe);
                }
            }
            return Ok(());
        }
        let root = parent.parent().ok_or(Refusal::Unsafe)?;
        if self.root.get_or_insert_with(|| root.to_owned()).as_path() != root {
            return Err(Refusal::Several);
        }
        if !building::is_shape_name(name) || !self.shapes.insert(name.to_owned()) {
            return Err(Refusal::Unsafe);
        }
        let destination = cursors.join(name);
        match &header.kind {
            EntryKind::File => {
                let bytes = contents(reader, size, MAX_SHAPE_BYTES)?;
                if !building::valid_xcursor(&bytes) {
                    return Err(Refusal::NotXcursor(name.into()));
                }
                File::create_new(destination)?.write_all(&bytes)?;
            }
            EntryKind::Link(target) | EntryKind::HardLink(target) => {
                let link = relative(target)?;
                let source = if matches!(header.kind, EntryKind::HardLink(_)) {
                    link.strip_prefix(parent).map_err(|_| Refusal::Unsafe)?
                } else {
                    link.as_path()
                };
                alias(source, &destination)?;
                self.links.push(destination);
            }
            EntryKind::Folder | EntryKind::Other => return Err(Refusal::Unsafe),
        }
        Ok(())
    }

    fn finish(mut self, archive: &Path, target: &Path) -> Result<String, Refusal> {
        if self.links.iter().any(|link| !link.is_file()) {
            return Err(Refusal::Unsafe);
        }
        if !ARROWS.iter().any(|name| self.shapes.contains(*name)) {
            return Err(Refusal::NoArrow);
        }
        let root = self.root.ok_or(Refusal::NoArrow)?;
        let name = self
            .names
            .remove(&root)
            .or_else(|| {
                let source = root.file_name().or_else(|| archive.file_stem())?.to_str()?;
                let name = source.strip_suffix(".tar").unwrap_or(source).trim();
                (!name.is_empty() && !name.chars().any(char::is_control))
                    .then(|| name.chars().take(MAX_NAME_CHARS).collect())
            })
            .ok_or(Refusal::Format)?;
        let mut index = File::create_new(target.join(INDEX))?;
        writeln!(index, "[Icon Theme]\nName={name}")?;
        Ok(name)
    }
}

fn alias(source: &Path, destination: &Path) -> Result<(), Refusal> {
    let name = source
        .to_str()
        .filter(|name| building::is_shape_name(name))
        .ok_or(Refusal::Unsafe)?;
    unix_fs::symlink(name, destination)?;
    Ok(())
}

fn relative(bytes: &[u8]) -> Result<PathBuf, Refusal> {
    let name = str::from_utf8(bytes).map_err(|_| Refusal::Unsafe)?;
    if name.is_empty()
        || name.len() > MAX_PATH_BYTES
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(Refusal::Unsafe);
    }
    let mut path = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(folder) => path.push(folder),
            Component::CurDir => {}
            _ => return Err(Refusal::Unsafe),
        }
    }
    Ok(path)
}

fn contents(reader: &mut Reader<'_>, size: u64, limit: u64) -> Result<Vec<u8>, Refusal> {
    if size > limit {
        return Err(Refusal::TooLarge);
    }
    let length = usize::try_from(size).map_err(|_| Refusal::TooLarge)?;
    let mut bytes = vec![0; length];
    let mut offset = 0;
    while offset < length {
        let read = reader.read(&mut bytes[offset..])?;
        if read == 0 {
            return Err(Refusal::Format);
        }
        offset += read;
    }
    if reader.read(&mut [0])? != 0 {
        return Err(Refusal::Format);
    }
    Ok(bytes)
}
