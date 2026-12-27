use std::cmp::Ordering;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_pacman::Ignored;
use mars_pacman::Relation;
use mars_pacman::SYNC_FOLDER;
use mars_pacman::vercmp;
use thiserror::Error;

use super::held::HeldPackages;
use super::local_db::{LOCAL_FOLDER, LocalDb, LocalDbError, LocalPackage};
use super::sync_db::{self, SyncDb, SyncDbError, SyncPackage};

pub(crate) const PACMAN_DB_FOLDER: &str = "/var/lib/pacman";

#[derive(Debug, Error)]
pub(crate) enum PackageDbsError {
    #[error(transparent)]
    Local(#[from] LocalDbError),
    #[error(transparent)]
    Sync(#[from] SyncDbError),
    #[error("reading what pacman ignores: {0}")]
    Ignored(io::Error),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PackageState<'db> {
    Available,
    Installed { version: &'db str },
    Update { version: &'db str, to: &'db str },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Update<'db> {
    pub(crate) installed: LocalPackage<'db>,
    pub(crate) to: &'db str,
    pub(crate) download_size: u64,
}

#[derive(Default)]
pub(crate) struct PackageDbs {
    local: LocalDb,
    repos: Vec<SyncDb>,
    held: HeldPackages,
    ignored: Ignored,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct HeldPackage<'db> {
    pub(crate) installed: LocalPackage<'db>,
    pub(crate) offered: &'db str,
    pub(crate) undone: Option<&'db str>,
}

impl PackageDbs {
    pub(crate) fn read(db_folder: &Path) -> Result<PackageDbs, PackageDbsError> {
        PackageDbs::read_with_newest_lists(db_folder, &[db_folder])
    }

    pub(crate) fn read_with_newest_lists(
        db_folder: &Path,
        list_sources: &[&Path],
    ) -> Result<PackageDbs, PackageDbsError> {
        let sync_folders: Vec<PathBuf> = list_sources
            .iter()
            .map(|source| source.join(SYNC_FOLDER))
            .collect();
        Ok(PackageDbs {
            local: LocalDb::read(&db_folder.join(LOCAL_FOLDER))?,
            repos: sync_db::read_configured_repos(&sync_folders)?,
            held: HeldPackages::read_now(),
            ignored: Ignored::configured().map_err(PackageDbsError::Ignored)?,
        })
    }

    #[must_use]
    pub(crate) fn installed(&self, name: &str) -> Option<LocalPackage<'_>> {
        self.local.package(name)
    }

    #[must_use]
    pub(crate) fn launchers(&self, name: &str) -> &[String] {
        self.local.launchers(name)
    }

    pub(crate) fn all_installed(&self) -> impl Iterator<Item = LocalPackage<'_>> {
        self.local.packages()
    }

    #[must_use]
    pub(crate) fn available(&self, name: &str) -> Option<SyncPackage<'_>> {
        self.repos.iter().find_map(|repo| repo.package(name))
    }

    #[must_use]
    pub(crate) fn repo_provides(&self, name: &str) -> bool {
        self.available(name).is_some()
            || self.all_available().any(|package| {
                package
                    .provides
                    .lines()
                    .any(|entry| Relation::of(entry).name == name)
            })
    }

    pub(crate) fn all_available(&self) -> impl Iterator<Item = SyncPackage<'_>> {
        self.repos
            .iter()
            .flat_map(SyncDb::packages)
            .filter(|package| {
                self.available(package.name)
                    .is_some_and(|first| first.repo == package.repo)
            })
    }

    #[must_use]
    pub(crate) fn is_foreign(&self, name: &str) -> bool {
        self.installed(name).is_some() && self.available(name).is_none()
    }

    #[must_use]
    pub(crate) fn checks_aur(&self, name: &str) -> bool {
        self.installed(name).is_some_and(|installed| {
            self.available(name).is_none()
                && (self.held.names(name) || !self.ignored.covers(name, installed.groups.lines()))
        })
    }

    #[must_use]
    pub(crate) fn takes_from_aur(&self, name: &str, offered_version: &str) -> bool {
        self.checks_aur(name)
            && !self.held.holds_back(name, offered_version)
            && self.installed(name).is_some_and(|installed| {
                vercmp(offered_version, installed.version) == Ordering::Greater
            })
    }

    #[must_use]
    pub(crate) fn state(&self, name: &str) -> PackageState<'_> {
        let Some(installed) = self.installed(name) else {
            return PackageState::Available;
        };
        match self.newer_than(&installed) {
            Some(candidate) => PackageState::Update {
                version: installed.version,
                to: candidate.version,
            },
            None => PackageState::Installed {
                version: installed.version,
            },
        }
    }

    #[must_use]
    pub(crate) fn updates(&self) -> Vec<Update<'_>> {
        self.all_installed()
            .filter_map(|installed| {
                let candidate = self.newer_than(&installed)?;
                Some(Update {
                    installed,
                    to: candidate.version,
                    download_size: candidate.download_size,
                })
            })
            .collect()
    }

    #[must_use]
    pub(crate) fn held(&self) -> Vec<HeldPackage<'_>> {
        self.all_installed()
            .filter_map(|installed| {
                let candidate = self.offered_over(&installed)?;
                let undone = self
                    .held
                    .undone_version_holding_back(installed.name, candidate.version);
                (undone.is_some() || self.is_ignored(&candidate)).then_some(HeldPackage {
                    installed,
                    offered: candidate.version,
                    undone,
                })
            })
            .collect()
    }

    #[must_use]
    pub(crate) fn holds_back(&self, name: &str, offered_version: &str) -> bool {
        self.held.holds_back(name, offered_version)
    }

    fn newer_than(&self, installed: &LocalPackage<'_>) -> Option<SyncPackage<'_>> {
        self.offered_over(installed).filter(|candidate| {
            !self.held.holds_back(installed.name, candidate.version) && !self.is_ignored(candidate)
        })
    }

    fn is_ignored(&self, candidate: &SyncPackage<'_>) -> bool {
        !self.held.names(candidate.name)
            && self
                .ignored
                .covers(candidate.name, candidate.groups.lines())
    }

    fn offered_over(&self, installed: &LocalPackage<'_>) -> Option<SyncPackage<'_>> {
        self.available(installed.name)
            .filter(|candidate| vercmp(candidate.version, installed.version) == Ordering::Greater)
    }
}

#[cfg(test)]
impl PackageDbs {
    pub(crate) fn of_descs(installed: &[(&str, &str)], offered: &[(&str, &str)]) -> PackageDbs {
        static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder =
            super::local_db::tests::local_db_folder(&format!("of-descs-{made}"), installed);
        let local = LocalDb::read(&folder).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let archive = mars_pacman::fixtures::desc_tar(offered);
        PackageDbs {
            local,
            repos: vec![SyncDb::from_archive("mars", archive.as_slice()).unwrap()],
            ..PackageDbs::default()
        }
    }
}

impl PackageState<'_> {
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            PackageState::Available => "available",
            PackageState::Installed { .. } => "installed",
            PackageState::Update { .. } => "update",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::local_db::tests::{FIREFOX_DESC, FOREIGN_DESC, local_db_folder};
    use super::super::sync_db::tests::{FIREFOX_SYNC_DESC, tar_gz};
    use super::*;

    const PACMAN_DESC: &str = "%NAME%\npacman\n\n%VERSION%\n7.1.0.r9.g54d9411-4\n\n\
        %BUILDDATE%\n1794117838\n\n%SIZE%\n5000000\n\n";
    const OLDER_PACMAN_SYNC_DESC: &str = "%NAME%\npacman\n\n%VERSION%\n7.1.0-1\n\n\
        %CSIZE%\n900000\n\n%ISIZE%\n4800000\n\n";

    fn package_dbs(test: &str) -> PackageDbs {
        let folder = local_db_folder(
            test,
            &[
                ("firefox-145.0-1", FIREFOX_DESC),
                ("localsend-bin-1.17.0-1", FOREIGN_DESC),
                ("pacman-7.1.0.r9.g54d9411-4", PACMAN_DESC),
            ],
        );
        let local = LocalDb::read(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let core = tar_gz(&[("pacman-7.1.0-1", OLDER_PACMAN_SYNC_DESC)]);
        let extra = tar_gz(&[("firefox-146.0-1", FIREFOX_SYNC_DESC)]);
        PackageDbs {
            local,
            repos: vec![
                SyncDb::from_archive("core", core.as_slice()).unwrap(),
                SyncDb::from_archive("extra", extra.as_slice()).unwrap(),
            ],
            held: HeldPackages::default(),
            ignored: Ignored::default(),
        }
    }

    #[test]
    fn only_newer_repo_versions_are_updates() {
        let dbs = package_dbs("only_newer_repo_versions_are_updates");
        assert_eq!(
            dbs.updates(),
            [Update {
                installed: dbs.installed("firefox").unwrap(),
                to: "146.0-1",
                download_size: 80_000_000,
            }]
        );
    }

    #[test]
    fn a_package_in_no_repo_is_foreign() {
        let dbs = package_dbs("a_package_in_no_repo_is_foreign");
        assert!(dbs.is_foreign("localsend-bin"));
        assert!(!dbs.is_foreign("firefox"));
        assert!(!dbs.is_foreign("not-installed"));
    }

    #[test]
    fn ignored_foreign_packages_are_left_out_before_the_aur_query() {
        let mut dbs = package_dbs("ignored-aur-names");
        let offer = ["localsend-bin".to_string()];
        assert!(crate::installed::still_waits(&offer, "1.18.0-1", &dbs));
        assert!(dbs.checks_aur("localsend-bin"));
        assert!(!dbs.checks_aur("firefox"));
        dbs.ignored = Ignored::of(&["localsend-*"], &[]);
        assert!(!dbs.checks_aur("localsend-bin"));
        assert!(!crate::installed::still_waits(&offer, "1.18.0-1", &dbs));
        dbs.ignored = Ignored::of(&[], &["local-tools"]);
        assert!(!dbs.checks_aur("localsend-bin"));
        assert!(!crate::installed::still_waits(&offer, "1.18.0-1", &dbs));
        assert!(!dbs.takes_from_aur("localsend-bin", "1.18.0-1"));
    }

    #[test]
    fn only_a_foreign_package_neither_held_nor_ignored_takes_a_newer_aur_version() {
        let mut dbs = package_dbs("only_a_foreign_package_takes_a_newer_aur_version");
        assert!(dbs.takes_from_aur("localsend-bin", "1.18.0-1"));
        assert!(!dbs.takes_from_aur("localsend-bin", "1.17.0-1"));
        assert!(!dbs.takes_from_aur("firefox", "150.0-1"));
        assert!(!dbs.takes_from_aur("not-installed", "1.0-1"));
        dbs.held = HeldPackages::parse("localsend-bin\t1.18.0-1\n");
        assert!(!dbs.takes_from_aur("localsend-bin", "1.18.0-1"));
        assert!(dbs.takes_from_aur("localsend-bin", "1.18.0-2"));
        dbs.held = HeldPackages::default();
        dbs.ignored = Ignored::of(&["localsend-*"], &[]);
        assert!(!dbs.takes_from_aur("localsend-bin", "1.18.0-1"));
    }

    #[test]
    fn a_held_package_is_no_update_until_a_newer_version_is_offered() {
        let mut dbs = package_dbs("a_held_package_is_no_update_until_a_newer_version_is_offered");
        dbs.held = HeldPackages::parse("firefox\t147.0-1\n");
        assert!(dbs.updates().is_empty());
        assert_eq!(
            dbs.state("firefox"),
            PackageState::Installed { version: "145.0-1" }
        );
        assert_eq!(
            dbs.held(),
            [HeldPackage {
                installed: dbs.installed("firefox").unwrap(),
                offered: "146.0-1",
                undone: Some("147.0-1"),
            }]
        );
        assert!(dbs.holds_back("firefox", "146.0-1"));
        assert!(!dbs.holds_back("firefox", "147.0-2"));
        dbs.held = HeldPackages::parse("firefox\t145.5-1\n");
        assert_eq!(dbs.updates().len(), 1);
        assert!(dbs.held().is_empty());
    }

    #[test]
    fn an_ignored_package_is_skipped_and_no_update() {
        let mut dbs = package_dbs("an_ignored_package_is_skipped_and_no_update");
        dbs.ignored = Ignored::of(&["firefox"], &[]);
        assert!(dbs.updates().is_empty());
        assert_eq!(
            dbs.state("firefox"),
            PackageState::Installed { version: "145.0-1" }
        );
        assert_eq!(
            dbs.held(),
            [HeldPackage {
                installed: dbs.installed("firefox").unwrap(),
                offered: "146.0-1",
                undone: None,
            }]
        );
    }

    #[test]
    fn pacman_ignoring_a_held_package_does_not_outlast_its_hold() {
        let mut dbs = package_dbs("pacman_ignoring_a_held_package_does_not_outlast_its_hold");
        dbs.ignored = Ignored::of(&["firefox"], &[]);
        dbs.held = HeldPackages::parse("firefox\t145.5-1\n");
        assert_eq!(dbs.updates().len(), 1);
        assert!(dbs.held().is_empty());
    }

    #[test]
    fn state_says_whether_a_newer_repo_version_waits() {
        let dbs = package_dbs("state_says_whether_a_newer_repo_version_waits");
        assert_eq!(
            dbs.state("firefox"),
            PackageState::Update {
                version: "145.0-1",
                to: "146.0-1"
            }
        );
        assert_eq!(
            dbs.state("pacman"),
            PackageState::Installed {
                version: "7.1.0.r9.g54d9411-4"
            }
        );
        assert_eq!(
            dbs.state("localsend-bin"),
            PackageState::Installed {
                version: "1.17.0-1"
            }
        );
        assert_eq!(dbs.state("chromium"), PackageState::Available);
    }

    #[test]
    fn a_package_in_two_repos_is_offered_once_from_the_first() {
        let mut dbs = package_dbs("a_package_in_two_repos_is_offered_once_from_the_first");
        let testing = tar_gz(&[("firefox-147.0-1", FIREFOX_SYNC_DESC)]);
        dbs.repos
            .push(SyncDb::from_archive("testing", testing.as_slice()).unwrap());
        let offered: Vec<(&str, &str)> = dbs
            .all_available()
            .map(|package| (package.repo, package.name))
            .collect();
        assert_eq!(offered, [("core", "pacman"), ("extra", "firefox")]);
    }
}
