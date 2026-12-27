use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use super::app_info;
use super::app_info::AppInfo;
use super::key_values;
use crate::util::xdg;

const KINDS_LAUNCHED: [&str; 4] = ["game", "application", "demo", "beta"];
const NAMES_OF_WHAT_GAMES_RUN_ON: [&str; 3] = ["Proton ", "Steam Linux Runtime", "Steamworks "];
const LIBRARY_FOLDER_DEPTH: usize = 2;
const MANIFEST_DEPTH: usize = 1;

#[must_use]
pub fn root() -> PathBuf {
    xdg::data().join("Steam")
}

pub struct Manifest {
    pub app_id: String,
    pub name: String,
    pub last_played: Option<f64>,
    pub bytes: u64,
    pub folder: Option<PathBuf>,
}

fn manifest(file: &Path) -> Option<Manifest> {
    let text = fs::read_to_string(file).ok()?;
    let values: HashMap<String, String> = key_values::pairs_at(&text, MANIFEST_DEPTH)
        .into_iter()
        .collect();
    let folder = values
        .get("installdir")
        .filter(|name| is_one_plain_name(name))
        .and_then(|name| Some(file.parent()?.join("common").join(name)));
    Some(Manifest {
        bytes: values
            .get("SizeOnDisk")
            .and_then(|bytes| bytes.parse().ok())
            .unwrap_or_default(),
        folder,
        app_id: values.get("appid")?.clone(),
        name: values.get("name")?.clone(),
        last_played: values
            .get("LastPlayed")
            .and_then(|stamp| stamp.parse().ok())
            .filter(|stamp| *stamp > 0.0),
    })
}

fn is_one_plain_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

#[must_use]
pub fn library_folders(root: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) else {
        return vec![];
    };
    key_values::pairs_at(&text, LIBRARY_FOLDER_DEPTH)
        .into_iter()
        .filter(|(key, _)| key == "path")
        .map(|(_, folder)| PathBuf::from(folder))
        .collect()
}

#[must_use]
pub fn manifest_of(root: &Path, app_id: &str) -> Option<Manifest> {
    library_folders(root)
        .iter()
        .find_map(|folder| manifest(&folder.join(format!("steamapps/appmanifest_{app_id}.acf"))))
}

#[must_use]
pub fn manifests(root: &Path) -> Vec<Manifest> {
    manifests_in(&library_folders(root))
}

#[must_use]
pub fn manifests_in(libraries: &[PathBuf]) -> Vec<Manifest> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for folder in libraries {
        let mut files: Vec<PathBuf> = fs::read_dir(folder.join("steamapps"))
            .map(|listing| listing.flatten().map(|file| file.path()).collect())
            .unwrap_or_default();
        files.sort();
        for file in files {
            let named_as_manifest = file.extension().is_some_and(|extension| extension == "acf")
                && file
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.starts_with("appmanifest_"));
            if !named_as_manifest {
                continue;
            }
            if let Some(manifest) = manifest(&file)
                && seen.insert(manifest.app_id.clone())
            {
                found.push(manifest);
            }
        }
    }
    found
}

#[must_use]
pub fn is_launched(name: &str, info: Option<&AppInfo>) -> bool {
    match info {
        Some(info) => KINDS_LAUNCHED.contains(&info.kind.to_lowercase().as_str()),
        None => !NAMES_OF_WHAT_GAMES_RUN_ON
            .iter()
            .any(|start| name.starts_with(start)),
    }
}

#[must_use]
pub fn launched_app_ids(root: &Path) -> Vec<String> {
    let info_by_app = app_info::of_every_app(root);
    manifests(root)
        .into_iter()
        .filter(|manifest| is_launched(&manifest.name, info_by_app.get(&manifest.app_id)))
        .map(|manifest| manifest.app_id)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;
    use mars_core_testkit::steam_app_info::App;
    use mars_core_testkit::steam_app_info::encoded;

    fn install(root: &Path, app_id: &str, name: &str) {
        fs::write(
            root.join(format!("steamapps/appmanifest_{app_id}.acf")),
            format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{app_id}\"\n\t\"name\"\t\t\"{name}\"\n}}\n"
            ),
        )
        .unwrap();
    }

    #[test]
    fn a_game_folder_is_one_name_and_never_a_way_out_of_its_library() {
        assert!(is_one_plain_name("Dust Runner"));
        for way_out in ["..", "../..", "/etc", "a/b", "", "."] {
            assert!(!is_one_plain_name(way_out), "{way_out}");
        }
    }

    #[test]
    fn the_runtimes_steam_installs_beside_games_are_not_launched() {
        let root = env::temp_dir().join(format!("mars-core-steam-installed-{}", process::id()));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::create_dir_all(root.join("appcache")).unwrap();
        fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
                root.display()
            ),
        )
        .unwrap();
        install(&root, "70", "Half-Life");
        install(&root, "1493710", "Proton Experimental");
        install(&root, "1628350", "Steam Linux Runtime 3.0 (sniper)");
        install(&root, "228980", "Steamworks Common Redistributables");
        install(&root, "90", "A Tool of Its Own");
        assert_eq!(launched_app_ids(&root), ["70", "90"]);

        fs::write(
            root.join("appcache/appinfo.vdf"),
            encoded(&[
                App::new(70, "game", "aa11"),
                App::new(90, "Tool", ""),
                App::new(1_493_710, "Tool", ""),
                App::new(1_628_350, "Tool", ""),
            ]),
        )
        .unwrap();
        assert_eq!(launched_app_ids(&root), ["70"]);
        fs::remove_dir_all(root).unwrap();
    }
}
