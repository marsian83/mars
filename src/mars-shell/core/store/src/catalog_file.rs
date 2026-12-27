use std::env;
use std::fs;
use std::fs::File;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::SystemTime;

use mars_fetch::download;
use mars_fetch::download::DownloadError;
use mars_store_catalog::CATALOG_URL;
use mars_store_catalog::Catalog;
use mars_store_catalog::CatalogError;
use mars_store_catalog::verify;
use thiserror::Error;

const CACHE_FOLDER: &str = "mars/store";
const CATALOG_NAME: &str = "catalog-v1.mcat";
const IMAGE_FOLDER: &str = "images";
const STALE_AFTER: Duration = Duration::from_hours(24);
const MAX_PACKED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CATALOG_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Error)]
pub(crate) enum RefreshError {
    #[error("downloading the catalog: {0}")]
    Download(#[from] DownloadError),
    #[error("{doing} the new catalog: {source}")]
    Io {
        doing: &'static str,
        source: io::Error,
    },
    #[error("the new catalog unpacks to over 512 MiB")]
    TooLarge,
    #[error("the new catalog: {0}")]
    Refused(#[from] CatalogError),
}

impl RefreshError {
    #[must_use]
    pub(crate) fn is_unanswered(&self) -> bool {
        matches!(
            self,
            RefreshError::Download(DownloadError::Offline | DownloadError::Failed)
        )
    }
}

pub(crate) struct CatalogFile {
    folder: PathBuf,
}

impl CatalogFile {
    #[must_use]
    pub(crate) fn in_cache() -> CatalogFile {
        let cache = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".cache")
            });
        CatalogFile {
            folder: cache.join(CACHE_FOLDER),
        }
    }

    fn path(&self) -> PathBuf {
        self.folder.join(CATALOG_NAME)
    }

    pub(crate) fn opened(&self) -> Result<Catalog, CatalogError> {
        Catalog::open(&self.path())
    }

    #[must_use]
    pub(crate) fn is_stale(&self) -> bool {
        let Ok(changed) = fs::metadata(self.path()).and_then(|meta| meta.modified()) else {
            return true;
        };
        SystemTime::now()
            .duration_since(changed)
            .is_ok_and(|age| age > STALE_AFTER)
    }

    pub(crate) fn refreshed(&self) -> Result<Catalog, RefreshError> {
        fs::create_dir_all(&self.folder).map_err(failed("making a folder for"))?;
        let packed = self.folder.join(format!("{CATALOG_NAME}.gz.part"));
        let unpacked = self.folder.join(format!("{CATALOG_NAME}.part"));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(failed("starting a download of"))?;
        runtime.block_on(download::downloaded(CATALOG_URL, &packed, MAX_PACKED_BYTES))?;
        let unpacking = unpack(&packed, &unpacked);
        fs::remove_file(&packed).ok();
        let installed = unpacking.and_then(|()| {
            let catalog = checked(&unpacked)?;
            fs::rename(&unpacked, self.path()).map_err(failed("moving in"))?;
            Ok(catalog)
        });
        if installed.is_err() {
            fs::remove_file(&unpacked).ok();
        }
        installed
    }

    #[must_use]
    pub(crate) fn image_folder(&self) -> PathBuf {
        self.folder.join(IMAGE_FOLDER)
    }
}

fn failed(doing: &'static str) -> impl Fn(io::Error) -> RefreshError {
    move |source| RefreshError::Io { doing, source }
}

fn unpack(packed: &Path, into: &Path) -> Result<(), RefreshError> {
    let input = File::open(packed).map_err(failed("opening"))?;
    let decoder = flate2::read::GzDecoder::new(input);
    let mut output = File::create(into).map_err(failed("writing"))?;
    let written = io::copy(&mut decoder.take(MAX_CATALOG_BYTES + 1), &mut output)
        .map_err(failed("unpacking"))?;
    if written > MAX_CATALOG_BYTES {
        return Err(RefreshError::TooLarge);
    }
    output.sync_all().map_err(failed("writing"))
}

fn checked(unpacked: &Path) -> Result<Catalog, RefreshError> {
    let bytes = fs::read(unpacked).map_err(failed("reading"))?;
    verify(&bytes)?;
    drop(bytes);
    Ok(Catalog::open(unpacked)?)
}
