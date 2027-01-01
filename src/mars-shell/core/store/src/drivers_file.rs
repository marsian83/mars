use std::cmp::Ordering;
use std::fs;
use std::fs::File;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::str;
use std::time::Duration;
use std::time::SystemTime;

use mars_driver_catalog::DRIVERS_URL;
use mars_driver_catalog::DriverCatalog;
use mars_driver_catalog::DriverCatalogError;
use mars_driver_catalog::fetched_file;
use mars_fetch::http::Curl;
use mars_fetch::http::Http;
use mars_fetch::http::HttpErr;
use thiserror::Error;

use crate::check_exit::CheckExit;
use crate::staleness::is_stale;

const AGENT: &str = "mars-store/1";
const MAX_TIME: Duration = Duration::from_mins(1);
const MAX_BYTES: u64 = 1024 * 1024;
const PART_EXTENSION: &str = "part";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Refreshed {
    AlreadyFresh,
    Unchanged,
    Downloaded,
}

#[derive(Debug, Error)]
pub(crate) enum DriversRefreshError {
    #[error("no state folder: neither XDG_STATE_HOME nor HOME is an absolute path")]
    NoStateFolder,
    #[error("downloading the driver catalog: {0}")]
    Download(#[from] HttpErr),
    #[error("the new driver catalog is not UTF-8")]
    NotText,
    #[error("the new driver catalog: {0}")]
    Refused(#[from] DriverCatalogError),
    #[error("the new driver catalog has serial {serial}, below the {kept} of the copy kept")]
    Older { serial: u64, kept: u64 },
    #[error(
        "the new driver catalog has serial {serial}, the same as the copy kept, but other content"
    )]
    SameSerial { serial: u64 },
    #[error("replacing {}: {source}", path.display())]
    Replace { path: PathBuf, source: io::Error },
}

impl DriversRefreshError {
    #[must_use]
    pub(crate) fn exit(&self) -> CheckExit {
        match self {
            DriversRefreshError::Download(HttpErr::Offline(_)) => CheckExit::Success,
            DriversRefreshError::NoStateFolder
            | DriversRefreshError::Download(_)
            | DriversRefreshError::NotText
            | DriversRefreshError::Refused(_)
            | DriversRefreshError::Older { .. }
            | DriversRefreshError::SameSerial { .. }
            | DriversRefreshError::Replace { .. } => CheckExit::Failure,
        }
    }
}

pub(crate) fn refreshed_when_stale() -> Result<Refreshed, DriversRefreshError> {
    let path = fetched_file().ok_or(DriversRefreshError::NoStateFolder)?;
    let curl = Curl::new(AGENT)
        .https_only()
        .within(MAX_TIME)
        .up_to(MAX_BYTES);
    refreshed(&path, &curl, SystemTime::now())
}

fn refreshed(
    path: &Path,
    http: &dyn Http,
    now: SystemTime,
) -> Result<Refreshed, DriversRefreshError> {
    if !is_stale(path, now) {
        return Ok(Refreshed::AlreadyFresh);
    }
    let bytes = http.get(DRIVERS_URL)?;
    if !u64::try_from(bytes.len()).is_ok_and(|length| length <= MAX_BYTES) {
        return Err(HttpErr::TooLarge(MAX_BYTES).into());
    }
    let text = str::from_utf8(&bytes).map_err(|_| DriversRefreshError::NotText)?;
    let serial = DriverCatalog::lenient(text)?.catalog.serial;
    let kept_bytes = fs::read(path).ok();
    if kept_bytes.as_deref() == Some(bytes.as_slice()) {
        touched(path, now).map_err(|source| DriversRefreshError::Replace {
            path: path.to_owned(),
            source,
        })?;
        return Ok(Refreshed::Unchanged);
    }
    if let Some(kept) = kept_bytes.as_deref().and_then(kept_serial) {
        match serial.cmp(&kept) {
            Ordering::Less => return Err(DriversRefreshError::Older { serial, kept }),
            Ordering::Equal => return Err(DriversRefreshError::SameSerial { serial }),
            Ordering::Greater => {}
        }
    }
    replaced(path, &bytes)?;
    Ok(Refreshed::Downloaded)
}

fn kept_serial(kept: &[u8]) -> Option<u64> {
    let text = str::from_utf8(kept).ok()?;
    DriverCatalog::lenient(text)
        .ok()
        .map(|read| read.catalog.serial)
}

fn touched(path: &Path, now: SystemTime) -> io::Result<()> {
    File::options().write(true).open(path)?.set_modified(now)
}

fn replaced(path: &Path, bytes: &[u8]) -> Result<(), DriversRefreshError> {
    let part = path.with_extension(PART_EXTENSION);
    let replacing = written_whole(&part, bytes).and_then(|()| fs::rename(&part, path));
    if replacing.is_err() {
        fs::remove_file(&part).ok();
    }
    replacing.map_err(|source| DriversRefreshError::Replace {
        path: path.to_owned(),
        source,
    })
}

fn written_whole(part: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(folder) = part.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = File::create(part)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::os::unix::fs::MetadataExt;
    use std::process;

    use super::*;

    const CATALOG: &str = r#"version = 1
serial = 2

[[driver]]
id = "reader"
kind = "fingerprint"
name = "Reader"
usb = ["1c7a:05a5"]
packages = ["reader"]
stock = "libfprint"
why = "https://example.com/reader"
from = "mars"
"#;
    const OLD: &str = "version = 1\nserial = 1\n";
    const DAY_AND_AN_HOUR: Duration = Duration::from_hours(25);

    enum Fake {
        Body(Vec<u8>),
        Offline,
        NotAsked,
    }

    impl Http for Fake {
        fn get(&self, _url: &str) -> Result<Vec<u8>, HttpErr> {
            match self {
                Fake::Body(body) => Ok(body.clone()),
                Fake::Offline => Err(HttpErr::Offline("no network in this test".to_owned())),
                Fake::NotAsked => panic!("a fresh copy is never downloaded"),
            }
        }

        fn get_with_secret_header(&self, _url: &str, _header: &str) -> Result<Vec<u8>, HttpErr> {
            panic!("the driver catalog is fetched without a secret header")
        }
    }

    fn file_in(test: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("mars-store-drivers-{}-{test}", process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        folder.join("drivers-v1.toml")
    }

    fn kept(path: &Path, text: &str) -> SystemTime {
        fs::write(path, text).unwrap();
        fs::metadata(path).unwrap().modified().unwrap()
    }

    fn body(text: &str) -> Fake {
        Fake::Body(text.as_bytes().to_vec())
    }

    fn cleaned(path: &Path) {
        fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn a_missing_copy_is_downloaded() {
        let path = file_in("missing");
        let refreshed = refreshed(&path, &body(CATALOG), SystemTime::now()).unwrap();
        assert_eq!(refreshed, Refreshed::Downloaded);
        assert_eq!(fs::read_to_string(&path).unwrap(), CATALOG);
        cleaned(&path);
    }

    #[test]
    fn a_copy_under_a_day_old_is_kept_without_asking() {
        let path = file_in("fresh");
        let changed = kept(&path, OLD);
        let now = changed + Duration::from_hours(23);
        assert_eq!(
            refreshed(&path, &Fake::NotAsked, now).unwrap(),
            Refreshed::AlreadyFresh
        );
        cleaned(&path);
    }

    #[test]
    fn a_copy_over_a_day_old_is_replaced() {
        let path = file_in("stale");
        let changed = kept(&path, OLD);
        let refreshed = refreshed(&path, &body(CATALOG), changed + DAY_AND_AN_HOUR).unwrap();
        assert_eq!(refreshed, Refreshed::Downloaded);
        assert_eq!(fs::read_to_string(&path).unwrap(), CATALOG);
        cleaned(&path);
    }

    #[test]
    fn a_copy_dated_in_the_future_is_stale() {
        let path = file_in("future");
        let changed = kept(&path, OLD);
        let now = changed - Duration::from_hours(1);
        assert_eq!(
            refreshed(&path, &body(CATALOG), now).unwrap(),
            Refreshed::Downloaded
        );
        cleaned(&path);
    }

    #[test]
    fn a_refused_download_keeps_the_old_copy() {
        let path = file_in("refused");
        let changed = kept(&path, OLD);
        let error = refreshed(&path, &body("serial = \"x\""), changed + DAY_AND_AN_HOUR)
            .expect_err("a broken catalog is refused");
        assert!(matches!(error, DriversRefreshError::Refused(_)));
        assert_eq!(error.exit(), CheckExit::Failure);
        assert_eq!(fs::read_to_string(&path).unwrap(), OLD);
        cleaned(&path);
    }

    #[test]
    fn a_download_with_a_lower_serial_than_the_kept_copy_is_refused() {
        let path = file_in("older");
        let newer = CATALOG.replace("serial = 2", "serial = 5");
        let changed = kept(&path, &newer);
        let error = refreshed(&path, &body(CATALOG), changed + DAY_AND_AN_HOUR)
            .expect_err("an older catalog never replaces a newer one");
        assert!(matches!(
            error,
            DriversRefreshError::Older { serial: 2, kept: 5 }
        ));
        assert_eq!(error.exit(), CheckExit::Failure);
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
        cleaned(&path);
    }

    #[test]
    fn a_download_with_the_kept_serial_but_other_bytes_is_refused() {
        let path = file_in("same-serial");
        let changed = kept(&path, CATALOG);
        let changed_text = CATALOG.replace("name = \"Reader\"", "name = \"Other reader\"");
        let error = refreshed(&path, &body(&changed_text), changed + DAY_AND_AN_HOUR)
            .expect_err("a changed catalog always carries a new serial");
        assert!(matches!(
            error,
            DriversRefreshError::SameSerial { serial: 2 }
        ));
        assert_eq!(error.exit(), CheckExit::Failure);
        assert_eq!(fs::read_to_string(&path).unwrap(), CATALOG);
        cleaned(&path);
    }

    #[test]
    fn a_kept_copy_that_does_not_read_is_replaced_whatever_the_serial() {
        let path = file_in("unreadable-kept");
        let changed = kept(&path, "serial = \"x\"");
        assert_eq!(
            refreshed(&path, &body(CATALOG), changed + DAY_AND_AN_HOUR).unwrap(),
            Refreshed::Downloaded
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), CATALOG);
        cleaned(&path);
    }

    #[test]
    fn an_oversized_download_is_refused() {
        let path = file_in("oversized");
        let changed = kept(&path, OLD);
        let mut huge = CATALOG.as_bytes().to_vec();
        huge.resize(usize::try_from(MAX_BYTES).unwrap() + 1, b'\n');
        let error = refreshed(&path, &Fake::Body(huge), changed + DAY_AND_AN_HOUR)
            .expect_err("over the limit");
        assert!(matches!(
            error,
            DriversRefreshError::Download(HttpErr::TooLarge(_))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), OLD);
        cleaned(&path);
    }

    #[test]
    fn a_failed_replace_leaves_no_part_file() {
        let path = file_in("part");
        fs::create_dir_all(path.join("in-the-way")).unwrap();
        let later = SystemTime::now() + Duration::from_hours(48);
        let error = refreshed(&path, &body(CATALOG), later).expect_err("a folder is in the way");
        assert!(matches!(error, DriversRefreshError::Replace { .. }));
        assert!(!path.with_extension(PART_EXTENSION).exists());
        cleaned(&path);
    }

    #[test]
    fn identical_bytes_are_not_rewritten_but_count_as_fresh() {
        let path = file_in("identical");
        let changed = kept(&path, CATALOG);
        let inode = fs::metadata(&path).unwrap().ino();
        let now = changed + DAY_AND_AN_HOUR;
        assert_eq!(
            refreshed(&path, &body(CATALOG), now).unwrap(),
            Refreshed::Unchanged
        );
        assert_eq!(fs::metadata(&path).unwrap().ino(), inode);
        assert!(!is_stale(&path, now));
        cleaned(&path);
    }

    #[test]
    fn offline_keeps_the_copy_and_is_not_a_failure() {
        let path = file_in("offline");
        let changed = kept(&path, OLD);
        let error =
            refreshed(&path, &Fake::Offline, changed + DAY_AND_AN_HOUR).expect_err("no network");
        assert_eq!(error.exit(), CheckExit::Success);
        assert_eq!(fs::read_to_string(&path).unwrap(), OLD);
        let error = refreshed(&path, &Fake::Body(vec![0xff]), changed + DAY_AND_AN_HOUR)
            .expect_err("not text");
        assert_eq!(error.exit(), CheckExit::Failure);
        cleaned(&path);
    }
}
