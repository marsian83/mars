use std::env;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::catalog::{Catalog, CatalogError, RemoteFile};
use super::font_kind::FontKind;
use super::install_error::InstallError;
use super::installing::{self, Installed, Job, Wanted};
use super::replaced;
use super::runner::{names_in_use, placed_uprights};
use super::text_size::TextSize;
use super::yours;
use crate::modules::theme::settings_file::{self, FontChoice, FontsSetting};
use crate::modules::theme::trial::SettingsFiles;

const SYSTEM_FONT: &str = "/usr/share/fonts/OTF/Geist-Regular.otf";

const CATALOG_TOML: &str = r#"repo = "google/fonts"
commit = "5bd87dfc525c8a0d1d8529d3684716e00c3fc59a"

[[text]]
id = "geist"
family = "Geist"

[[text]]
id = "inter"
family = "Inter"
files = ["ofl/inter/Inter[opsz,wght].ttf", "ofl/inter/Inter-Italic[opsz,wght].ttf"]
licence = "OFL"

[[code]]
id = "geist-mono"
family = "GeistMono Nerd Font"

[[code]]
id = "space-mono"
family = "Space Mono"
files = ["ofl/spacemono/SpaceMono-Regular.ttf", "ofl/spacemono/SpaceMono-Bold.ttf"]
"#;

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-fonts-{}-{name}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn catalog_from(dir: &Path, text: &str) -> Result<Catalog, CatalogError> {
    let file = dir.join("fonts.toml");
    fs::write(&file, text).unwrap();
    Catalog::read(&file)
}

fn settings_in(dir: &Path) -> SettingsFiles {
    SettingsFiles {
        saved: dir.join("config/settings.toml"),
        trial: dir.join("core/trial-settings.toml"),
    }
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn folder_with_old_fonts(dir: &Path) -> PathBuf {
    let folder = dir.join("fonts/mars/text");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("Old[wght].ttf"), "an old font").unwrap();
    fs::write(
        folder.join(".Old-Italic[wght].ttf.incoming"),
        "a broken download",
    )
    .unwrap();
    folder
}

fn picked(file: &Path) -> Wanted {
    Wanted::Picked {
        id: yours::id_of(file),
        file: file.to_path_buf(),
    }
}

async fn installed_with(
    dir: &Path,
    folder: &Path,
    wanted: Wanted,
) -> Result<Installed, InstallError> {
    let job = Job {
        folder: folder.to_path_buf(),
        kind: FontKind::Text,
        settings: settings_in(dir),
        wanted,
    };
    installing::installed(job).await
}

#[test]
fn the_catalog_lists_each_kind_with_the_raw_url_of_its_upright_face() {
    let dir = scratch("listing");
    let catalog = catalog_from(&dir, CATALOG_TOML).unwrap();
    assert_eq!(
        catalog.listing(),
        json!({
            "text": [
                {"id": "geist", "family": "Geist", "preview": null, "easy_to_read": false},
                {"id": "inter", "family": "Inter", "preview": "https://raw.githubusercontent.com/google/fonts/5bd87dfc525c8a0d1d8529d3684716e00c3fc59a/ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf", "easy_to_read": false},
            ],
            "code": [
                {"id": "geist-mono", "family": "GeistMono Nerd Font", "preview": null, "easy_to_read": false},
                {"id": "space-mono", "family": "Space Mono", "preview": "https://raw.githubusercontent.com/google/fonts/5bd87dfc525c8a0d1d8529d3684716e00c3fc59a/ofl/spacemono/SpaceMono-Regular.ttf", "easy_to_read": false},
            ],
        })
    );
    let inter = catalog.font(FontKind::Text, "inter").unwrap();
    let files = catalog.remote_files(inter);
    assert_eq!(files[1].name, "Inter-Italic[opsz,wght].ttf");
    assert_eq!(inter.upright_name(), Some("Inter[opsz,wght].ttf"));
    assert_eq!(
        catalog
            .default_font(FontKind::Code)
            .map(|font| font.id.as_str()),
        Some("geist-mono")
    );
    assert!(catalog.font(FontKind::Code, "inter").is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_catalog_that_breaks_a_rule_is_refused() {
    let dir = scratch("refused");
    let default_with_files = CATALOG_TOML.replacen(
        "family = \"Geist\"\n",
        "family = \"Geist\"\nfiles = [\"ofl/geist/Geist[wght].ttf\"]\n",
        1,
    );
    let twice = CATALOG_TOML.replace("id = \"space-mono\"", "id = \"geist-mono\"");
    let picked_id = CATALOG_TOML.replace("id = \"inter\"", "id = \"file\"");
    let no_family = CATALOG_TOML.replace("family = \"Inter\"\n", "");
    let no_commit = CATALOG_TOML.replace("commit = ", "pinned = ");
    for (broken, why) in [
        (default_with_files.as_str(), "the default has files"),
        (twice.as_str(), "an id twice"),
        (picked_id.as_str(), "the id a picked file has"),
        (no_family.as_str(), "no family"),
        (no_commit.as_str(), "no commit"),
        ("repo = \"google/fonts\"\n[[text]\n", "not TOML"),
    ] {
        assert!(catalog_from(&dir, broken).is_err(), "{why}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_repo_catalog_reads_with_its_defaults_first() {
    let repo_catalog =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../theme/fonts.toml");
    let catalog = Catalog::read(&repo_catalog).unwrap();
    let listing = catalog.listing();
    assert_eq!(listing["text"][0]["family"], "Geist");
    assert_eq!(listing["code"][0]["family"], "GeistMono Nerd Font");
    assert_eq!(listing["text"].as_array().unwrap().len(), 25);
    assert_eq!(listing["code"].as_array().unwrap().len(), 17);
    for (kind, family) in [
        ("text", "Atkinson Hyperlegible Next"),
        ("code", "Atkinson Hyperlegible Mono"),
    ] {
        let easy: Vec<&Value> = listing[kind]
            .as_array()
            .unwrap()
            .iter()
            .filter(|font| font["easy_to_read"] == true)
            .map(|font| &font["family"])
            .collect();
        assert_eq!(easy, [family]);
    }
}

#[tokio::test]
async fn a_picked_file_is_copied_in_beside_the_font_it_replaces() {
    let dir = scratch("picked");
    let folder = folder_with_old_fonts(&dir);
    let installed = installed_with(&dir, &folder, picked(Path::new(SYSTEM_FONT)))
        .await
        .unwrap();
    let choice = FontChoice {
        id: "file:Geist-Regular".into(),
        family: "Geist".into(),
    };
    assert_eq!(installed.choice.as_ref(), Some(&choice));
    assert_eq!(installed.upright, Some(folder.join("Geist-Regular.otf")));
    assert_eq!(names_in(&folder), ["Geist-Regular.otf", "Old[wght].ttf"]);
    assert!(Path::new(SYSTEM_FONT).exists(), "copied, not moved");
    let saved = settings_file::read_settings(&dir.join("config/settings.toml")).unwrap();
    assert_eq!(saved.fonts.text, Some(choice));
    assert_eq!(saved.fonts.code, None);
    let uprights = placed_uprights(&dir.join("fonts/mars"), &saved.fonts, &Catalog::default());
    assert_eq!(
        uprights.get(&FontKind::Text),
        Some(&folder.join("Geist-Regular.otf"))
    );
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn a_file_that_isnt_a_font_changes_nothing() {
    let dir = scratch("not-a-font");
    let folder = folder_with_old_fonts(&dir);
    let fake = dir.join("fake.ttf");
    fs::write(&fake, "<html>not found</html>").unwrap();
    let refused = installed_with(&dir, &folder, picked(&fake)).await;
    assert_eq!(
        refused.unwrap_err().to_string(),
        "fake.ttf isn't a font file"
    );
    assert_eq!(
        names_in(&folder),
        [".Old-Italic[wght].ttf.incoming", "Old[wght].ttf"]
    );
    assert!(!dir.join("config/settings.toml").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn a_failed_download_changes_nothing() {
    let dir = scratch("download");
    let folder = folder_with_old_fonts(&dir);
    let unreachable = RemoteFile {
        url: format!("file://{SYSTEM_FONT}"),
        name: "Geist-Regular.otf".into(),
    };
    let wanted = Wanted::Listed {
        choice: FontChoice {
            id: "geist-copy".into(),
            family: "Geist".into(),
        },
        files: vec![unreachable],
    };
    let refused = installed_with(&dir, &folder, wanted).await;
    assert_eq!(refused.unwrap_err().to_string(), "Couldn't download Geist");
    assert_eq!(
        names_in(&folder),
        [".Old-Italic[wght].ttf.incoming", "Old[wght].ttf"]
    );
    assert!(!dir.join("config/settings.toml").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn a_settings_file_that_cant_be_written_leaves_the_fonts_as_they_were() {
    let dir = scratch("settings");
    let folder = folder_with_old_fonts(&dir);
    fs::create_dir_all(dir.join("config")).unwrap();
    fs::write(dir.join("config/settings.toml"), "[fonts\n").unwrap();
    let refused = installed_with(&dir, &folder, picked(Path::new(SYSTEM_FONT))).await;
    assert!(matches!(refused, Err(InstallError::Settings(_))));
    assert_eq!(
        names_in(&folder),
        [".Old-Italic[wght].ttf.incoming", "Old[wght].ttf"]
    );
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn the_default_clears_its_table_and_keeps_the_font_it_replaces() {
    let dir = scratch("default");
    let folder = folder_with_old_fonts(&dir);
    let saved = dir.join("config/settings.toml");
    fs::create_dir_all(dir.join("config")).unwrap();
    fs::write(
        &saved,
        "[theme]\nscheme = \"nord\"\n\n[fonts.text]\nid = \"inter\"\nfamily = \"Inter\"\n\n[fonts.code]\nid = \"fira-code\"\nfamily = \"Fira Code\"\n",
    )
    .unwrap();
    let installed = installed_with(&dir, &folder, Wanted::Default)
        .await
        .unwrap();
    assert_eq!(installed.choice, None);
    assert_eq!(installed.upright, None);
    assert_eq!(names_in(&folder), ["Old[wght].ttf"]);
    let settings = settings_file::read_settings(&saved).unwrap();
    assert_eq!(
        settings.fonts,
        FontsSetting {
            text: None,
            code: Some(FontChoice {
                id: "fira-code".into(),
                family: "Fira Code".into(),
            }),
            size: TextSize::default(),
        }
    );
    assert_eq!(settings.theme.scheme.as_deref(), Some("nord"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_catalog_font_is_found_by_its_upright_file_once_placed() {
    let dir = scratch("uprights");
    let catalog = catalog_from(&dir, CATALOG_TOML).unwrap();
    let fonts_folder = dir.join("fonts/mars");
    let code = fonts_folder.join("code");
    fs::create_dir_all(&code).unwrap();
    let setting = FontsSetting {
        text: Some(FontChoice {
            id: "inter".into(),
            family: "Inter".into(),
        }),
        code: Some(FontChoice {
            id: "space-mono".into(),
            family: "Space Mono".into(),
        }),
        size: TextSize::default(),
    };
    fs::write(code.join("SpaceMono-Bold.ttf"), "bold").unwrap();
    fs::write(code.join("SpaceMono-Regular.ttf"), "regular").unwrap();
    let uprights = placed_uprights(&fonts_folder, &setting, &catalog);
    assert_eq!(
        uprights.get(&FontKind::Code),
        Some(&code.join("SpaceMono-Regular.ttf"))
    );
    assert_eq!(uprights.get(&FontKind::Text), None, "inter isn't on disk");
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn a_font_kept_twice_is_one_copy_listed_first() {
    let dir = scratch("kept");
    let folder = dir.join("yours/text");
    let other = dir.join("Other.otf");
    fs::copy(SYSTEM_FONT, &other).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(&other)
        .unwrap()
        .set_len(fs::metadata(SYSTEM_FONT).unwrap().len() + 4)
        .unwrap();
    let first = yours::kept(&folder, Path::new(SYSTEM_FONT)).await.unwrap();
    let second = yours::kept(&folder, &other).await.unwrap();
    filetime_back(&second);
    let again = yours::kept(&folder, Path::new(SYSTEM_FONT)).await.unwrap();
    assert_eq!(first, again);
    assert_eq!(names_in(&folder).len(), 2);
    let listed = yours::listed(folder.clone()).await;
    let files: Vec<&Path> = listed.iter().map(|font| font.file.as_path()).collect();
    assert_eq!(files, [first.as_path(), second.as_path()]);
    assert_eq!(listed[0].family, "Geist");
    assert_eq!(listed[0].id, yours::id_of(&first));
    fs::remove_dir_all(dir).unwrap();
}

fn filetime_back(file: &Path) {
    let an_hour_ago = std::time::SystemTime::now() - std::time::Duration::from_hours(1);
    fs::File::options()
        .append(true)
        .open(file)
        .unwrap()
        .set_modified(an_hour_ago)
        .unwrap();
}

#[tokio::test]
async fn a_file_that_isnt_a_font_is_not_kept() {
    let dir = scratch("kept-not-a-font");
    let folder = dir.join("yours/text");
    let fake = dir.join("fake.ttf");
    fs::write(&fake, "<html>not found</html>").unwrap();
    let refused = yours::kept(&folder, &fake).await;
    assert_eq!(
        refused.unwrap_err().to_string(),
        "fake.ttf isn't a font file"
    );
    assert!(names_in(&folder).is_empty());
    let picture = dir.join("photo.png");
    fs::write(&picture, "png").unwrap();
    assert!(yours::kept(&folder, &picture).await.is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn going_back_to_a_font_leaves_its_file_untouched() {
    let dir = scratch("going-back");
    let folder = folder_with_old_fonts(&dir);
    let first = installed_with(&dir, &folder, picked(Path::new(SYSTEM_FONT)))
        .await
        .unwrap();
    let file = first.upright.unwrap();
    let inode = fs::metadata(&file).unwrap().ino();
    installed_with(&dir, &folder, Wanted::Default)
        .await
        .unwrap();
    let again = installed_with(&dir, &folder, picked(Path::new(SYSTEM_FONT)))
        .await
        .unwrap();
    assert_eq!(again.upright.as_ref(), Some(&file));
    assert_eq!(fs::metadata(&file).unwrap().ino(), inode);
    assert_eq!(names_in(&folder), ["Geist-Regular.otf", "Old[wght].ttf"]);
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn another_file_of_the_same_family_goes_at_once() {
    let dir = scratch("namesake");
    let folder = folder_with_old_fonts(&dir);
    fs::copy(SYSTEM_FONT, folder.join("Geist-Before.otf")).unwrap();
    installed_with(&dir, &folder, picked(Path::new(SYSTEM_FONT)))
        .await
        .unwrap();
    assert_eq!(names_in(&folder), ["Geist-Regular.otf", "Old[wght].ttf"]);
    fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn a_login_removes_every_font_but_the_one_in_use() {
    let dir = scratch("login");
    let folder = folder_with_old_fonts(&dir);
    let installed = installed_with(&dir, &folder, picked(Path::new(SYSTEM_FONT)))
        .await
        .unwrap();
    let setting = FontsSetting {
        text: installed.choice,
        code: None,
        size: TextSize::default(),
    };
    let catalog = Catalog::default();
    let uprights = placed_uprights(&dir.join("fonts/mars"), &setting, &catalog);
    let upright = uprights.get(&FontKind::Text).map(PathBuf::as_path);
    let in_use = names_in_use(FontKind::Text, &setting, &catalog, upright).unwrap();
    assert_eq!(replaced::all_removed(&folder, &in_use).await, 1);
    assert_eq!(names_in(&folder), ["Geist-Regular.otf"]);
    assert_eq!(replaced::all_removed(&folder, &in_use).await, 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn every_file_of_a_catalog_font_is_in_use_and_an_unknown_font_names_none() {
    let dir = scratch("in-use");
    let catalog = catalog_from(&dir, CATALOG_TOML).unwrap();
    let chosen = |id: &str| FontsSetting {
        text: None,
        code: Some(FontChoice {
            id: id.into(),
            family: "Space Mono".into(),
        }),
        size: TextSize::default(),
    };
    let names = names_in_use(FontKind::Code, &chosen("space-mono"), &catalog, None).unwrap();
    assert!(
        names
            .iter()
            .eq(["SpaceMono-Bold.ttf", "SpaceMono-Regular.ttf"])
    );
    assert_eq!(
        names_in_use(FontKind::Code, &chosen("gone"), &catalog, None),
        None
    );
    fs::remove_dir_all(dir).unwrap();
}
