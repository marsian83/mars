use std::env;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::thread;

use crate::pacman::PACMAN_DB_FOLDER;
use crate::pacman::PACMAN_LOCK_FILE;
use crate::pacman::PackageDbs;
use crate::pacman::PackageDbsError;
use crate::pacman::PackagesWatch;
use crate::part_of_mars::PartOfMars;
use crate::plan::PrivateSync;
use crate::restart_rule::RestartRule;

const PACMAN_DB_FOLDER_OVERRIDE: &str = "MARS_STORE_PACMAN_DB";

#[derive(Default)]
pub(crate) struct Live {
    pub(crate) packages: PackageDbs,
    pub(crate) part_of_mars: PartOfMars,
    pub(crate) restart: RestartRule,
}

impl Live {
    fn read(db_folder: &Path, own_lists: &Path) -> Result<Live, PackageDbsError> {
        Ok(Live {
            packages: PackageDbs::read_with_newest_lists(db_folder, &[db_folder, own_lists])?,
            part_of_mars: PartOfMars::read(db_folder),
            restart: RestartRule::of_running_kernel(),
        })
    }

    #[must_use]
    pub(crate) fn is_removable(&self, package: &str) -> bool {
        self.packages.installed(package).is_some() && self.part_of_mars.lets_remove(package)
    }
}

#[must_use]
pub(crate) fn pacman_db_folder() -> PathBuf {
    env::var_os(PACMAN_DB_FOLDER_OVERRIDE)
        .map_or_else(|| PathBuf::from(PACMAN_DB_FOLDER), PathBuf::from)
}

pub(crate) fn read_now() -> Result<Live, PackageDbsError> {
    Live::read(&pacman_db_folder(), PrivateSync::in_cache().db_path())
}

#[must_use]
pub(crate) fn pacman_is_running() -> bool {
    pacman_db_folder().join(PACMAN_LOCK_FILE).exists()
}

pub(crate) fn read_now_and_after_each_change(
    still_listening: impl Fn(Result<Live, PackageDbsError>) -> bool + Send + 'static,
) -> io::Result<()> {
    let db_folder = pacman_db_folder();
    let own_lists = PrivateSync::in_cache().db_path().to_owned();
    thread::Builder::new()
        .name("packages".to_string())
        .spawn(move || {
            let watch = PackagesWatch::start(&db_folder, &own_lists).inspect_err(|error| {
                log::warn!("package changes show only after the Store restarts: {error}");
            });
            loop {
                if !still_listening(Live::read(&db_folder, &own_lists)) {
                    return;
                }
                let Ok(watch) = &watch else {
                    return;
                };
                if let Err(error) = watch.wait_for_change() {
                    log::warn!("waiting for packages to change: {error}");
                    return;
                }
            }
        })
        .map(drop)
}
