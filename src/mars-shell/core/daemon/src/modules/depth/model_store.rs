use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use mars_fetch::download::{self, DownloadError};
use mars_fetch::http::hex;
use rustix::fs::OFlags;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::task;

use crate::util::remove_if_present;
use crate::util::xdg;

const FOLDER: &str = "mars/models";
const PIN_LINE: &str = include_str!("model-pin");
const MODEL_SUFFIX: &str = ".onnx";
const PART_SUFFIX: &str = ".part";
const UNUSED_SINCE_SUFFIX: &str = ".unused-since";
const LOCK_SUFFIX: &str = ".lock";
const LOCK_FILE_MODE: u32 = 0o600;
const LONGEST_DOWNLOAD: Duration = Duration::from_mins(30);
const HASH_CHUNK_BYTES: usize = 1 << 20;

static PIN: LazyLock<Pin> = LazyLock::new(|| {
    Pin::read(PIN_LINE).expect("model-pin is one line: FILE BYTES SHA256 URL, FILE ending in .onnx")
});

struct Pin {
    file: &'static str,
    stem: &'static str,
    bytes: u64,
    sha256: &'static str,
    url: &'static str,
}

impl Pin {
    fn read(line: &'static str) -> Option<Pin> {
        let mut fields = line.split_whitespace();
        let file = fields.next()?;
        let pin = Pin {
            file,
            stem: file.strip_suffix(MODEL_SUFFIX)?,
            bytes: fields.next()?.parse().ok()?,
            sha256: fields.next()?,
            url: fields.next()?,
        };
        fields.next().is_none().then_some(pin)
    }
}

#[derive(Debug, Error)]
pub(super) enum FetchError {
    #[error("{0}")]
    Download(#[from] DownloadError),
    #[error("the download's sha256 is {0}, not the pinned one")]
    Mismatch(String),
    #[error("{0}")]
    File(#[from] io::Error),
    #[error("{0}")]
    Hashing(#[from] task::JoinError),
}

impl FetchError {
    pub(super) fn is_offline(&self) -> bool {
        matches!(self, FetchError::Download(DownloadError::Offline))
    }

    pub(super) fn may_pass(&self) -> bool {
        matches!(
            self,
            FetchError::Download(DownloadError::Offline | DownloadError::Failed)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OnDisk {
    Present,
    Missing,
}

#[derive(Clone)]
pub(super) struct ModelStore {
    folder: PathBuf,
}

impl ModelStore {
    pub(super) fn in_state_folder() -> ModelStore {
        ModelStore {
            folder: xdg::state().join(FOLDER),
        }
    }

    pub(super) fn model_file(&self) -> PathBuf {
        self.folder.join(PIN.file)
    }

    fn part_file(&self) -> PathBuf {
        self.folder.join(format!("{}{PART_SUFFIX}", PIN.file))
    }

    fn unused_since_file(&self) -> PathBuf {
        self.folder
            .join(format!("{}{UNUSED_SINCE_SUFFIX}", PIN.stem))
    }

    fn lock_file(&self) -> PathBuf {
        self.folder.join(format!("{}{LOCK_SUFFIX}", PIN.stem))
    }

    pub(super) fn has_model(&self) -> bool {
        fs::metadata(self.model_file()).is_ok_and(|model| model.len() == PIN.bytes)
    }

    pub(super) async fn noted_unused(&self) -> io::Result<()> {
        let store = self.clone();
        task::spawn_blocking(move || store.note_unused())
            .await
            .map_err(io::Error::other)?
    }

    pub(super) async fn noted_used(&self) -> io::Result<OnDisk> {
        let store = self.clone();
        task::spawn_blocking(move || store.note_used())
            .await
            .map_err(io::Error::other)?
    }

    fn note_unused(&self) -> io::Result<()> {
        let _cleanup_kept_out = self.locked()?;
        remove_if_present(&self.part_file())?;
        let unused_since = self.unused_since_file();
        if unused_since.exists() {
            return Ok(());
        }
        File::create(unused_since).map(drop)
    }

    fn note_used(&self) -> io::Result<OnDisk> {
        let _cleanup_kept_out = self.locked()?;
        remove_if_present(&self.unused_since_file())?;
        Ok(if self.has_model() {
            OnDisk::Present
        } else {
            OnDisk::Missing
        })
    }

    fn locked(&self) -> io::Result<File> {
        fs::create_dir_all(&self.folder)?;
        let path = self.lock_file();
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(LOCK_FILE_MODE)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed())
            .open(&path)?;
        if !lock.metadata()?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{} isn't a plain file, so it can't be a lock",
                    path.display()
                ),
            ));
        }
        lock.lock()?;
        Ok(lock)
    }

    pub(super) async fn fetched(&self) -> Result<(), FetchError> {
        tokio::fs::create_dir_all(&self.folder).await?;
        let part = self.part_file();
        download::downloaded_within(PIN.url, &part, PIN.bytes, LONGEST_DOWNLOAD).await?;
        let hashed = part.clone();
        let sha256 = task::spawn_blocking(move || sha256_on_disk(&hashed)).await??;
        if sha256 != PIN.sha256 {
            tokio::fs::remove_file(&part).await?;
            return Err(FetchError::Mismatch(sha256));
        }
        tokio::fs::rename(&part, self.model_file()).await?;
        Ok(())
    }
}

fn sha256_on_disk(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    file.sync_all()?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; HASH_CHUNK_BYTES];
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&chunk[..read]);
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("mars-depth-{}-{name}", process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn going_unused_keeps_the_first_time_and_drops_a_partial_download() {
        let folder = scratch("unused");
        let store = ModelStore {
            folder: folder.clone(),
        };
        fs::write(store.part_file(), "half").unwrap();
        store.note_unused().unwrap();
        let first = fs::metadata(store.unused_since_file())
            .unwrap()
            .modified()
            .unwrap();
        store.note_unused().unwrap();
        let second = fs::metadata(store.unused_since_file())
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(first, second);
        assert!(!store.part_file().exists());
        assert_eq!(store.note_used().unwrap(), OnDisk::Missing);
        assert!(!store.unused_since_file().exists());
        assert!(store.lock_file().is_file());
        fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn a_lock_that_is_a_link_is_refused() {
        let folder = scratch("link");
        let store = ModelStore {
            folder: folder.clone(),
        };
        let elsewhere = folder.join("elsewhere");
        fs::write(&elsewhere, "").unwrap();
        fs::write(store.unused_since_file(), "").unwrap();
        std::os::unix::fs::symlink(&elsewhere, store.lock_file()).unwrap();
        assert!(store.note_used().is_err());
        assert!(store.unused_since_file().exists());
        fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn a_cut_short_model_is_not_the_model() {
        let folder = scratch("short");
        let store = ModelStore {
            folder: folder.clone(),
        };
        fs::write(store.model_file(), "").unwrap();
        assert!(!store.has_model());
        fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn the_pin_names_the_model_and_the_files_beside_it() {
        let store = ModelStore {
            folder: PathBuf::from("/models"),
        };
        assert_eq!(
            store.model_file(),
            Path::new("/models/depth-anything-v2-small-fp32.onnx")
        );
        assert_eq!(
            store.unused_since_file(),
            Path::new("/models/depth-anything-v2-small-fp32.unused-since")
        );
        assert_eq!(
            store.lock_file(),
            Path::new("/models/depth-anything-v2-small-fp32.lock")
        );
        assert_eq!(PIN.sha256.len(), 64);
        assert!(PIN.url.starts_with("https://"));
    }

    #[test]
    fn a_pin_with_a_missing_or_extra_field_is_refused() {
        assert!(Pin::read("model.onnx 12 abc").is_none());
        assert!(Pin::read("model.onnx 12 abc https://example.org/m more").is_none());
        assert!(Pin::read("model.bin 12 abc https://example.org/m").is_none());
        assert!(Pin::read("model.onnx twelve abc https://example.org/m").is_none());
    }

    #[test]
    fn the_hash_reads_the_whole_file() {
        let folder = scratch("hash");
        let file = folder.join("abc");
        fs::write(&file, "abc").unwrap();
        assert_eq!(
            sha256_on_disk(&file).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        fs::remove_dir_all(&folder).ok();
    }
}
