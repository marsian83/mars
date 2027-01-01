use std::env;
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_link_files::FileInfo;
use mars_link_files::Sinks;
use mars_link_files::Sources;
use mars_link_files::TransferId;
use rustix::fs::CWD;
use rustix::fs::RenameFlags;

const FOLDER: &str = "mars-link";
const DOWNLOADS: &str = "Downloads";
const USER_DIRS: &str = "user-dirs.dirs";
const DOWNLOAD_KEY: &str = "XDG_DOWNLOAD_DIR";
const WHOLE_SUFFIXES: [&str; 4] = [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"];
const MOST_TWINS: u32 = 10_000;
const SPARE_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn folder() -> Option<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from)?;
    let downloads = env::var_os(DOWNLOAD_KEY)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| from_user_dirs(&home))
        .unwrap_or_else(|| home.join(DOWNLOADS));
    Some(downloads.join(FOLDER))
}

fn from_user_dirs(home: &Path) -> Option<PathBuf> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    let text = fs::read_to_string(config.join(USER_DIRS)).ok()?;
    let line = text
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix(DOWNLOAD_KEY)?.trim().strip_prefix('='))?;
    let value = line.trim().trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

pub(crate) fn room_for(folder: &Path, bytes: u64) -> Result<(), u64> {
    let existing = folder
        .ancestors()
        .find(|path| path.exists())
        .unwrap_or(folder);
    let Ok(stats) = rustix::fs::statvfs(existing) else {
        return Ok(());
    };
    let free = stats.f_bavail.saturating_mul(stats.f_frsize);
    if free >= bytes.saturating_add(SPARE_BYTES) {
        Ok(())
    } else {
        Err(free)
    }
}

pub(crate) struct PathSources(pub(crate) Vec<PathBuf>);

impl Sources for PathSources {
    fn open(&mut self, index: usize) -> io::Result<File> {
        let path = self.0.get(index).ok_or(io::ErrorKind::NotFound)?;
        File::open(path)
    }
}

pub(crate) struct DownloadSinks {
    folder: PathBuf,
    transfer: TransferId,
    names: Vec<String>,
}

impl DownloadSinks {
    pub(crate) fn new(folder: PathBuf, transfer: TransferId, files: &[FileInfo]) -> Self {
        Self {
            folder,
            transfer,
            names: files.iter().map(|file| file.name.clone()).collect(),
        }
    }

    fn partial(&self, index: usize) -> PathBuf {
        self.folder
            .join(format!(".{FOLDER}-{}-{index}.part", self.transfer))
    }
}

impl Sinks for DownloadSinks {
    fn create(&mut self, index: usize) -> io::Result<File> {
        fs::create_dir_all(&self.folder)?;
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(self.partial(index))
    }

    fn keep(&mut self, index: usize) -> io::Result<String> {
        let name = self.names.get(index).ok_or(io::ErrorKind::NotFound)?;
        let partial = self.partial(index);
        for twin in 1..=MOST_TWINS {
            let target = self.folder.join(twin_name(name, twin));
            match rename_unless_taken(&partial, &target) {
                Ok(()) => return Ok(target.display().to_string()),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn discard(&mut self, index: usize) {
        fs::remove_file(self.partial(index)).ok();
    }
}

fn rename_unless_taken(from: &Path, to: &Path) -> io::Result<()> {
    match rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(error) if error == rustix::io::Errno::INVAL || error == rustix::io::Errno::NOSYS => {
            if to.exists() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn twin_name(name: &str, twin: u32) -> String {
    if twin <= 1 {
        return name.to_owned();
    }
    let (stem, suffix) = name.split_at(suffix_at(name));
    format!("{stem} ({twin}){suffix}")
}

fn suffix_at(name: &str) -> usize {
    let lower = name.to_ascii_lowercase();
    WHOLE_SUFFIXES
        .iter()
        .find(|suffix| lower.ends_with(**suffix) && lower.len() > suffix.len())
        .map(|suffix| name.len() - suffix.len())
        .or_else(|| name.rfind('.').filter(|at| *at > 0))
        .unwrap_or(name.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twins_get_a_number_before_the_extension() {
        assert_eq!(twin_name("boarding-pass.pdf", 1), "boarding-pass.pdf");
        assert_eq!(twin_name("boarding-pass.pdf", 2), "boarding-pass (2).pdf");
        assert_eq!(twin_name("archive.tar.gz", 3), "archive (3).tar.gz");
        assert_eq!(twin_name("Backup.TAR.XZ", 2), "Backup (2).TAR.XZ");
        assert_eq!(twin_name("notes.v2.txt", 2), "notes.v2 (2).txt");
        assert_eq!(twin_name("README", 2), "README (2)");
        assert_eq!(twin_name(".bashrc", 2), ".bashrc (2)");
    }

    #[test]
    fn a_received_file_never_replaces_another() {
        let folder = env::temp_dir().join(format!("mars-link-twins-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        let files = [FileInfo {
            name: "same.txt".to_owned(),
            size: 1,
            mime: String::new(),
        }];
        let mut first = DownloadSinks::new(folder.clone(), TransferId(1), &files);
        let mut second = DownloadSinks::new(folder.clone(), TransferId(2), &files);
        drop(first.create(0).unwrap());
        drop(second.create(0).unwrap());
        assert!(first.keep(0).unwrap().ends_with("same.txt"));
        assert!(second.keep(0).unwrap().ends_with("same (2).txt"));
        fs::remove_dir_all(&folder).ok();
    }
}
