use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const PACMAN_DATABASE: &str = "var/lib/pacman";
const PACMAN_DATABASE_OVERRIDE: &str = "MARS_STORE_PACMAN_DB";
const LOCAL_DATABASE: &str = "local";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageFolder {
    pub name: String,
    pub path: PathBuf,
}

#[must_use]
pub fn pacman_database(system_root: &Path) -> PathBuf {
    env::var_os(PACMAN_DATABASE_OVERRIDE)
        .filter(|folder| !folder.is_empty())
        .map_or_else(|| system_root.join(PACMAN_DATABASE), PathBuf::from)
}

#[must_use]
pub fn local_database(pacman_database: &Path) -> PathBuf {
    pacman_database.join(LOCAL_DATABASE)
}

pub fn folders(local_database: &Path) -> impl Iterator<Item = PackageFolder> {
    fs::read_dir(local_database)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry
                .file_name()
                .to_str()
                .and_then(package_name)?
                .to_string();
            Some(PackageFolder {
                name,
                path: entry.path(),
            })
        })
}

#[must_use]
pub fn is_installed(local_database: &Path, wanted: &str) -> bool {
    folders(local_database).any(|folder| folder.name == wanted)
}

fn package_name(folder: &str) -> Option<&str> {
    let (rest, _release) = folder.rsplit_once('-')?;
    let (name, _version) = rest.rsplit_once('-')?;
    Some(name)
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    #[test]
    fn a_package_folder_is_its_name_then_version_and_release() {
        assert_eq!(package_name("steam-1.0.0.85-1"), Some("steam"));
        assert_eq!(
            package_name("steam-native-runtime-1.0.0.75-2"),
            Some("steam-native-runtime")
        );
        assert_eq!(package_name("lib32-mesa-1:25.1.0-1"), Some("lib32-mesa"));
        assert_eq!(package_name("steam-1.0"), None);
        assert_eq!(package_name("ALPM_DB_VERSION"), None);
    }

    #[test]
    fn a_package_is_installed_when_the_local_database_has_its_folder() {
        let root = env::temp_dir().join(format!("installed-package-{}", process::id()));
        let local = local_database(&root.join(PACMAN_DATABASE));
        fs::create_dir_all(local.join("steam-native-runtime-1.0.0.75-2")).unwrap();
        fs::write(local.join("ALPM_DB_VERSION"), "9\n").unwrap();
        let listed: Vec<PackageFolder> = folders(&local).collect();
        let runtime_installed = is_installed(&local, "steam-native-runtime");
        let steam_installed = is_installed(&local, "steam");
        let nowhere_installed = is_installed(&root.join("nowhere"), "steam");
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            listed,
            [PackageFolder {
                name: "steam-native-runtime".to_string(),
                path: local.join("steam-native-runtime-1.0.0.75-2"),
            }]
        );
        assert!(runtime_installed);
        assert!(!steam_installed);
        assert!(!nowhere_installed);
    }
}
