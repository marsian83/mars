use std::fs::File;
use std::io;
use std::io::{BufRead, BufReader, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;

use super::desc::{self, DamagedDesc, Span, TextPool};

pub(super) const SYNC_FOLDER: &str = "sync";
const PACMAN_CONF_TOOL: &str = "pacman-conf";
const REPO_LIST_ARG: &str = "--repo-list";
const DB_SUFFIX: &str = ".db";
const READ_BUFFER_BYTES: usize = 64 * 1024;
const GZIP_MAGIC: &[u8] = &[0x1f, 0x8b];
const TAR_HEADER_BYTES: usize = 512;
const TAR_BLOCK_BYTES: u64 = 512;
const TAR_NAME: Range<usize> = 0..100;
const TAR_SIZE: Range<usize> = 124..136;
const TAR_TYPE: usize = 156;
const TAR_MAGIC: Range<usize> = 257..262;
const USTAR_MAGIC: &[u8] = b"ustar";
const TAR_REGULAR_FILE: [u8; 2] = [b'0', 0];
const OCTAL: u32 = 8;
const DESC_FILE: &[u8] = b"desc";

#[derive(Clone, Copy, Debug)]
pub(crate) struct SyncPackage<'db> {
    pub(crate) repo: &'db str,
    pub(crate) name: &'db str,
    pub(crate) version: &'db str,
    pub(crate) summary: &'db str,
    pub(crate) download_size: u64,
    pub(crate) installed_size: u64,
    pub(crate) provides: &'db str,
}

struct SyncRecord {
    name: Span,
    version: Span,
    summary: Span,
    download_size: u64,
    installed_size: u64,
    provides: Span,
}

#[derive(Debug, Error)]
pub(crate) enum DamagedArchive {
    #[error(transparent)]
    Read(#[from] io::Error),
    #[error("a tar header is not valid (not a tar or gzip archive?)")]
    Header,
    #[error("a package's desc: {0}")]
    Desc(#[from] DamagedDesc),
}

#[derive(Debug, Error)]
#[error("reading {}: {source}", path.display())]
pub(crate) struct SyncDbError {
    path: PathBuf,
    source: DamagedArchive,
}

enum Compression {
    Gzip,
    Plain,
}

impl Compression {
    fn of(head: &[u8]) -> Compression {
        if head.starts_with(GZIP_MAGIC) {
            Compression::Gzip
        } else {
            Compression::Plain
        }
    }
}

pub(crate) struct SyncDb {
    repo: String,
    text: TextPool,
    records: Vec<SyncRecord>,
}

impl SyncDb {
    pub(crate) fn read(path: &Path, repo: &str) -> Result<SyncDb, SyncDbError> {
        let failed = |source: DamagedArchive| SyncDbError {
            path: path.to_owned(),
            source,
        };
        let file = File::open(path).map_err(|error| failed(error.into()))?;
        SyncDb::from_archive(repo, BufReader::with_capacity(READ_BUFFER_BYTES, file))
            .map_err(failed)
    }

    pub(super) fn from_archive(
        repo: &str,
        mut archive: impl BufRead,
    ) -> Result<SyncDb, DamagedArchive> {
        let mut db = SyncDb {
            repo: repo.to_owned(),
            text: TextPool::default(),
            records: Vec::new(),
        };
        let compression = Compression::of(archive.fill_buf()?);
        match compression {
            Compression::Gzip => db.add_descs(flate2::bufread::GzDecoder::new(archive))?,
            Compression::Plain => db.add_descs(archive)?,
        }
        let text = &db.text;
        db.records
            .sort_unstable_by(|left, right| text.text(left.name).cmp(text.text(right.name)));
        db.text.shrink_to_fit();
        Ok(db)
    }

    fn add_descs(&mut self, mut tar: impl Read) -> Result<(), DamagedArchive> {
        let mut header = [0; TAR_HEADER_BYTES];
        let mut desc_bytes = Vec::new();
        loop {
            tar.read_exact(&mut header)?;
            if header.iter().all(|&byte| byte == 0) {
                return Ok(());
            }
            if &header[TAR_MAGIC] != USTAR_MAGIC {
                return Err(DamagedArchive::Header);
            }
            let size = entry_size(&header)?;
            let mut entry = (&mut tar).take(size.next_multiple_of(TAR_BLOCK_BYTES));
            if is_desc(&header) {
                desc_bytes.clear();
                (&mut entry).take(size).read_to_end(&mut desc_bytes)?;
                let record = sync_record(&String::from_utf8_lossy(&desc_bytes), &mut self.text)?;
                self.records.push(record);
            }
            io::copy(&mut entry, &mut io::sink())?;
        }
    }

    #[must_use]
    pub(crate) fn package(&self, name: &str) -> Option<SyncPackage<'_>> {
        let index = self
            .records
            .binary_search_by(|record| self.text.text(record.name).cmp(name))
            .ok()?;
        Some(self.view(&self.records[index]))
    }

    pub(crate) fn packages(&self) -> impl Iterator<Item = SyncPackage<'_>> {
        self.records.iter().map(|record| self.view(record))
    }

    fn view(&self, record: &SyncRecord) -> SyncPackage<'_> {
        SyncPackage {
            repo: &self.repo,
            name: self.text.text(record.name),
            version: self.text.text(record.version),
            summary: self.text.text(record.summary),
            download_size: record.download_size,
            installed_size: record.installed_size,
            provides: self.text.text(record.provides),
        }
    }
}

pub(super) fn read_configured_repos(folder: &Path) -> Result<Vec<SyncDb>, SyncDbError> {
    let repos = configured_repos().map_err(|error| SyncDbError {
        path: PathBuf::from(PACMAN_CONF_TOOL),
        source: error.into(),
    })?;
    let mut dbs = Vec::new();
    for repo in &repos {
        let path = folder.join(format!("{repo}{DB_SUFFIX}"));
        match SyncDb::read(&path, repo) {
            Ok(db) => dbs.push(db),
            Err(error) if error.is_missing_file() => {}
            Err(error) => return Err(error),
        }
    }
    Ok(dbs)
}

pub(crate) fn configured_repos() -> io::Result<Vec<String>> {
    let output = Command::new(PACMAN_CONF_TOOL).arg(REPO_LIST_ARG).output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{PACMAN_CONF_TOOL} {REPO_LIST_ARG}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let mut repos: Vec<String> = Vec::new();
    for repo in String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
    {
        if !repo.is_empty() && !repos.iter().any(|known| known == repo) {
            repos.push(repo.to_owned());
        }
    }
    Ok(repos)
}

impl SyncDbError {
    fn is_missing_file(&self) -> bool {
        let DamagedArchive::Read(error) = &self.source else {
            return false;
        };
        error.kind() == io::ErrorKind::NotFound
    }
}

fn entry_size(header: &[u8; TAR_HEADER_BYTES]) -> Result<u64, DamagedArchive> {
    let digits = header[TAR_SIZE]
        .split(|&byte| byte == 0 || byte == b' ')
        .find(|part| !part.is_empty())
        .ok_or(DamagedArchive::Header)?;
    let digits = std::str::from_utf8(digits).map_err(|_| DamagedArchive::Header)?;
    u64::from_str_radix(digits, OCTAL).map_err(|_| DamagedArchive::Header)
}

fn is_desc(header: &[u8; TAR_HEADER_BYTES]) -> bool {
    let name_field = &header[TAR_NAME];
    let name_length = name_field
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(name_field.len());
    let name = &name_field[..name_length];
    let file_name = name.rsplit(|&byte| byte == b'/').next().unwrap_or(name);
    TAR_REGULAR_FILE.contains(&header[TAR_TYPE]) && file_name == DESC_FILE
}

fn sync_record(desc: &str, text: &mut TextPool) -> Result<SyncRecord, DamagedDesc> {
    let mut name = None;
    let mut version = None;
    let mut summary = Span::default();
    let mut download_size = 0;
    let mut installed_size = 0;
    let mut provides = Span::default();
    for section in desc::sections(desc) {
        match section.key {
            "NAME" => name = Some(text.keep(section.value)),
            "VERSION" => version = Some(text.keep(section.value)),
            "DESC" => summary = text.keep(section.value),
            "CSIZE" => download_size = section.number()?,
            "ISIZE" => installed_size = section.number()?,
            "PROVIDES" => provides = text.keep(section.value),
            _ => {}
        }
    }
    Ok(SyncRecord {
        name: name.ok_or_else(|| desc::missing("NAME"))?,
        version: version.ok_or_else(|| desc::missing("VERSION"))?,
        summary,
        download_size,
        installed_size,
        provides,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Write;

    use flate2::Compression as GzipLevel;
    use flate2::write::GzEncoder;

    use super::*;

    pub(crate) const FIREFOX_SYNC_DESC: &str = "%FILENAME%\nfirefox-146.0-1-x86_64.pkg.tar.zst\n\n\
        %NAME%\nfirefox\n\n%VERSION%\n146.0-1\n\n%DESC%\nFast, Private & Safe Web Browser\n\n\
        %CSIZE%\n80000000\n\n%ISIZE%\n260000000\n\n%PROVIDES%\nwebbrowser\n\n\
        %DEPENDS%\ngtk3\nlibxt\nnss\n\n";
    const ACL_SYNC_DESC: &str = "%NAME%\nacl\n\n%VERSION%\n2.4.0-1\n\n%CSIZE%\n150821\n\n";

    fn tar_header(name: &str, size: usize, type_flag: u8) -> [u8; TAR_HEADER_BYTES] {
        let mut header = [0; TAR_HEADER_BYTES];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        header[TAR_TYPE] = type_flag;
        header[257..265].copy_from_slice(b"ustar\x0000");
        header
    }

    pub(crate) fn tar_gz(descs: &[(&str, &str)]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (folder, desc) in descs {
            tar.extend_from_slice(&tar_header(&format!("{folder}/"), 0, b'5'));
            tar.extend_from_slice(&tar_header(&format!("{folder}/desc"), desc.len(), b'0'));
            tar.extend_from_slice(desc.as_bytes());
            tar.resize(tar.len().next_multiple_of(TAR_HEADER_BYTES), 0);
        }
        tar.resize(tar.len() + 2 * TAR_HEADER_BYTES, 0);
        let mut gzip = GzEncoder::new(Vec::new(), GzipLevel::fast());
        gzip.write_all(&tar).unwrap();
        gzip.finish().unwrap()
    }

    #[test]
    fn reads_a_gzipped_sync_db_sorted_by_name() {
        let archive = tar_gz(&[
            ("firefox-146.0-1", FIREFOX_SYNC_DESC),
            ("acl-2.4.0-1", ACL_SYNC_DESC),
        ]);
        let db = SyncDb::from_archive("extra", archive.as_slice()).unwrap();

        let names: Vec<&str> = db.packages().map(|package| package.name).collect();
        assert_eq!(names, ["acl", "firefox"]);
        let firefox = db.package("firefox").unwrap();
        assert_eq!(firefox.repo, "extra");
        assert_eq!(firefox.version, "146.0-1");
        assert_eq!(firefox.summary, "Fast, Private & Safe Web Browser");
        assert_eq!(firefox.download_size, 80_000_000);
        assert_eq!(db.package("acl").unwrap().summary, "");
    }

    #[test]
    fn a_cut_off_archive_is_an_error() {
        let archive = tar_gz(&[("acl-2.4.0-1", ACL_SYNC_DESC)]);
        let mut tar = Vec::new();
        flate2::read::GzDecoder::new(archive.as_slice())
            .read_to_end(&mut tar)
            .unwrap();
        tar.truncate(TAR_HEADER_BYTES * 2);
        assert!(SyncDb::from_archive("core", tar.as_slice()).is_err());
    }

    #[test]
    fn something_that_is_not_a_tar_is_refused() {
        let not_tar = [b'x'; TAR_HEADER_BYTES];
        assert!(matches!(
            SyncDb::from_archive("core", not_tar.as_slice()),
            Err(DamagedArchive::Header)
        ));
    }
}
