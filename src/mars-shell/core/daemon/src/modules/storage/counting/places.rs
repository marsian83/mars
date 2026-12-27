use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::relied_on::READ_BY_SHELLS;
use super::rows::Row;
use crate::util::xdg;

const PACMAN_DOWNLOADS: &str = "var/cache/pacman/pkg";
const EVERY_PROFILE: &str = "Profile *";
const LINKED_PACKAGES: &str = "links";
const UV_DOWNLOADS: &str = "uv";
const UV_SETTINGS: &str = "uv/uv.toml";
const UV_SETTINGS_OF_ALL: &str = "etc/uv/uv.toml";
const UV_LINK_MODE: &str = "UV_LINK_MODE";
const LINKED_BY_UV: &str = "symlink";
const HOLD_MORE_THAN_A_CACHE: [&str; 2] = ["ccache.conf", "fuzz"];

pub(super) type Programs = &'static [&'static str];

#[derive(Clone, Copy)]
enum Base {
    Home,
    Config,
    Cache,
    Data,
    Root,
}

const NOBODY: Programs = &[];
const RUST: Programs = &["cargo", "rustc", "rust-analyzer"];
const NPM: Programs = &["npm", "npx"];
const YARN: Programs = &["yarn", "yarnpkg"];
const PNPM: Programs = &["pnpm", "pnpx"];
const BUN: Programs = &["bun", "bunx"];
const PIP: Programs = &["pip", "pip3", "pipx", "poetry"];
const UV: Programs = &["uv", "uvx"];
const GO: Programs = &["go", "gopls"];
const JAVA: Programs = &["java", "gradle"];
const COMPILERS: Programs = &["sccache", "ccache", "rustc", "cargo", "cc1", "cc1plus"];

type Line = (Base, &'static str, Row, Option<&'static str>, Programs);

const PLACES: [Line; 43] = [
    (Base::Data, "Trash", Row::Trash, None, NOBODY),
    (
        Base::Home,
        ".npm/_cacache",
        Row::ProjectDownloads,
        Some("npm"),
        NPM,
    ),
    (
        Base::Cache,
        "yarn",
        Row::ProjectDownloads,
        Some("Yarn"),
        YARN,
    ),
    (
        Base::Cache,
        "pnpm",
        Row::ProjectDownloads,
        Some("pnpm"),
        PNPM,
    ),
    (
        Base::Data,
        "pnpm/store",
        Row::ProjectDownloads,
        Some("pnpm"),
        PNPM,
    ),
    (
        Base::Home,
        ".bun/install/cache",
        Row::ProjectDownloads,
        Some("Bun"),
        BUN,
    ),
    (Base::Cache, "pip", Row::ProjectDownloads, Some("pip"), PIP),
    (Base::Cache, "uv", Row::ProjectDownloads, Some("uv"), UV),
    (
        Base::Home,
        "go/pkg/mod",
        Row::ProjectDownloads,
        Some("Go"),
        GO,
    ),
    (
        Base::Home,
        ".cargo/registry",
        Row::ProjectDownloads,
        Some("Cargo"),
        RUST,
    ),
    (
        Base::Home,
        ".cargo/git",
        Row::ProjectDownloads,
        Some("Cargo"),
        RUST,
    ),
    (
        Base::Home,
        ".gradle/caches",
        Row::ProjectDownloads,
        Some("Gradle"),
        JAVA,
    ),
    (
        Base::Cache,
        "sccache",
        Row::CompilerCache,
        Some("sccache"),
        COMPILERS,
    ),
    (
        Base::Cache,
        "ccache",
        Row::CompilerCache,
        Some("ccache"),
        COMPILERS,
    ),
    (Base::Cache, "go-build", Row::CompilerCache, Some("Go"), GO),
    (
        Base::Home,
        ".minecraft",
        Row::Games,
        Some("Minecraft"),
        NOBODY,
    ),
    (
        Base::Data,
        "PrismLauncher",
        Row::Games,
        Some("Prism Launcher"),
        NOBODY,
    ),
    (Base::Data, "lutris", Row::Games, Some("Lutris"), NOBODY),
    (Base::Data, "bottles", Row::Games, Some("Bottles"), NOBODY),
    (Base::Home, "Games", Row::Games, None, NOBODY),
    (Base::Home, ".ollama", Row::AiModels, Some("Ollama"), NOBODY),
    (
        Base::Home,
        ".lmstudio",
        Row::AiModels,
        Some("LM Studio"),
        NOBODY,
    ),
    (
        Base::Cache,
        "huggingface",
        Row::AiModels,
        Some("Hugging Face"),
        NOBODY,
    ),
    (
        Base::Cache,
        "mars-dictate",
        Row::AiModels,
        Some("Dictation"),
        NOBODY,
    ),
    (
        Base::Data,
        "mars-dictate",
        Row::AiModels,
        Some("Dictation"),
        NOBODY,
    ),
    (
        Base::Home,
        ".rustup",
        Row::CodingTools,
        Some("Rust"),
        NOBODY,
    ),
    (Base::Home, ".cargo", Row::CodingTools, Some("Rust"), NOBODY),
    (Base::Home, ".nvm", Row::CodingTools, Some("Node"), NOBODY),
    (Base::Config, "nvm", Row::CodingTools, Some("Node"), NOBODY),
    (Base::Home, ".bun", Row::CodingTools, Some("Bun"), NOBODY),
    (Base::Home, "go", Row::CodingTools, Some("Go"), NOBODY),
    (
        Base::Home,
        "Android",
        Row::CodingTools,
        Some("Android"),
        NOBODY,
    ),
    (
        Base::Home,
        ".android",
        Row::CodingTools,
        Some("Android"),
        NOBODY,
    ),
    (
        Base::Home,
        ".espressif",
        Row::CodingTools,
        Some("ESP32"),
        NOBODY,
    ),
    (
        Base::Home,
        ".gradle",
        Row::CodingTools,
        Some("Java"),
        NOBODY,
    ),
    (Base::Home, ".m2", Row::CodingTools, Some("Java"), NOBODY),
    (Base::Home, ".jdks", Row::CodingTools, Some("Java"), NOBODY),
    (Base::Data, "flatpak", Row::Apps, Some("Flatpak"), NOBODY),
    (
        Base::Root,
        "var/lib/flatpak",
        Row::Apps,
        Some("Flatpak"),
        NOBODY,
    ),
    (Base::Root, "var/log", Row::Logs, Some("logs"), NOBODY),
    (
        Base::Root,
        "var/lib/systemd/coredump",
        Row::Logs,
        Some("crashes"),
        NOBODY,
    ),
    (Base::Root, "tmp", Row::Logs, Some("temporary"), NOBODY),
    (Base::Root, "var/tmp", Row::Logs, Some("temporary"), NOBODY),
];

struct Browser {
    name: &'static str,
    programs: Programs,
    config: Option<&'static str>,
    cache: &'static str,
}

const BROWSERS: [Browser; 7] = [
    Browser {
        name: "Zen",
        programs: &["zen", "zen-bin", "zen-browser"],
        config: None,
        cache: "zen",
    },
    Browser {
        name: "Firefox",
        programs: &["firefox", "firefox-bin", "firefox-esr"],
        config: None,
        cache: "mozilla",
    },
    Browser {
        name: "Chrome",
        programs: &["chrome"],
        config: Some("google-chrome"),
        cache: "google-chrome",
    },
    Browser {
        name: "Chromium",
        programs: &["chromium"],
        config: Some("chromium"),
        cache: "chromium",
    },
    Browser {
        name: "Brave",
        programs: &["brave"],
        config: Some("BraveSoftware/Brave-Browser"),
        cache: "BraveSoftware",
    },
    Browser {
        name: "Edge",
        programs: &["msedge"],
        config: Some("microsoft-edge"),
        cache: "microsoft-edge",
    },
    Browser {
        name: "Vivaldi",
        programs: &["vivaldi-bin"],
        config: Some("vivaldi"),
        cache: "vivaldi",
    },
];
const CACHES_BESIDE_THE_PROFILES: [&str; 6] = [
    "component_crx_cache",
    "extensions_crx_cache",
    "GPUPersistentCache",
    "GraphiteDawnCache",
    "GrShaderCache",
    "ShaderCache",
];
const CACHES_IN_A_PROFILE: [&str; 6] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
];
const PROFILES: [&str; 2] = ["Default", EVERY_PROFILE];

const USER_FOLDERS: [(&str, Row); 6] = [
    ("DOWNLOAD", Row::Downloads),
    ("VIDEOS", Row::Videos),
    ("MUSIC", Row::Music),
    ("PICTURES", Row::Pictures),
    ("DOCUMENTS", Row::Documents),
    ("DESKTOP", Row::Documents),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    JustCount,
    ForProjects,
    ForProjectsAndLooseFiles,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) path: PathBuf,
    pub(super) row: Row,
    pub(super) item: Option<String>,
    pub(super) programs: Programs,
    pub(super) look: Look,
}

impl Place {
    #[must_use]
    pub(super) fn new(path: PathBuf, row: Row, item: Option<&str>) -> Place {
        Place {
            path,
            row,
            item: item.map(str::to_string),
            programs: NOBODY,
            look: Look::JustCount,
        }
    }

    #[must_use]
    pub(super) fn used_by(self, programs: Programs) -> Place {
        Place { programs, ..self }
    }

    #[must_use]
    fn looked_through(self, look: Look) -> Place {
        Place { look, ..self }
    }
}

pub(in super::super) struct Layout {
    pub(in super::super) root: PathBuf,
    pub(super) home: PathBuf,
    pub(super) config: PathBuf,
    pub(super) cache: PathBuf,
    pub(super) data: PathBuf,
    pub(super) state: PathBuf,
    pub(super) user_folders: Vec<(Row, PathBuf)>,
}

impl Layout {
    #[must_use]
    pub(in super::super) fn of_this_user() -> Layout {
        let named = xdg::user_dirs();
        let user_folders = USER_FOLDERS
            .iter()
            .filter_map(|(key, row)| {
                let folder = named.iter().find(|folder| folder.key == *key)?;
                Some((*row, folder.path.clone()))
            })
            .collect();
        let layout = Layout {
            root: crate::util::system_root::system_root(),
            home: xdg::home(),
            config: xdg::config(),
            cache: xdg::cache(),
            data: xdg::data(),
            state: xdg::state(),
            user_folders,
        };
        match fs::canonicalize(&layout.home) {
            Ok(real_home) => layout.moved_to(&real_home),
            Err(_) => layout,
        }
    }

    fn moved_to(self, real_home: &Path) -> Layout {
        let moved = |path: &Path| match path.strip_prefix(&self.home) {
            Ok(inside) => real_home.join(inside),
            Err(_) => path.to_path_buf(),
        };
        Layout {
            home: real_home.to_path_buf(),
            config: moved(&self.config),
            cache: moved(&self.cache),
            data: moved(&self.data),
            state: moved(&self.state),
            user_folders: self
                .user_folders
                .iter()
                .map(|(row, path)| (*row, moved(path)))
                .collect(),
            root: self.root,
        }
    }

    fn base(&self, base: Base) -> &Path {
        match base {
            Base::Home => &self.home,
            Base::Config => &self.config,
            Base::Cache => &self.cache,
            Base::Data => &self.data,
            Base::Root => &self.root,
        }
    }

    #[must_use]
    pub(super) fn places(&self) -> Vec<Place> {
        let mut places: Vec<Place> = PLACES
            .iter()
            .map(|(base, path, row, item, programs)| {
                let path = self.base(*base).join(path);
                let is_needed = match row {
                    Row::ProjectDownloads => self.projects_link_into(&path),
                    Row::CompilerCache => HOLD_MORE_THAN_A_CACHE
                        .iter()
                        .any(|kept| path.join(kept).exists()),
                    _ => false,
                };
                let row = if is_needed { Row::CodingTools } else { *row };
                Place::new(path, row, *item).used_by(programs)
            })
            .collect();
        places.extend(BROWSERS.iter().flat_map(|browser| self.browser(browser)));
        places.extend(self.user_folders.iter().filter_map(|(row, path)| {
            let look = match row {
                Row::Downloads => Look::ForProjectsAndLooseFiles,
                _ => Look::ForProjects,
            };
            self.is_a_folder_of_its_own(path)
                .then(|| Place::new(path.clone(), *row, None).looked_through(look))
        }));
        places.extend(self.mars_folders());
        places.extend(self.what_apps_saved());
        places.extend(self.top_folders());
        places.push(Place::new(self.home.clone(), Row::Files, None));
        places
    }

    #[must_use]
    pub(super) fn places_on(&self, disk_top: &Path) -> [Place; 2] {
        let user = rustix::process::getuid().as_raw();
        [
            Place::new(disk_top.join(format!(".Trash-{user}")), Row::Trash, None),
            Place::new(self.root.join(PACMAN_DOWNLOADS), Row::AppDownloads, None),
        ]
    }

    #[must_use]
    pub(super) fn folders_to_open(&self) -> Vec<(Row, &Path)> {
        let named = self.user_folders.iter();
        let named = named.map(|(row, path)| (*row, path.as_path()));
        named
            .filter(|(_, path)| self.is_a_folder_of_its_own(path))
            .chain([(Row::Files, self.home.as_path())])
            .collect()
    }

    fn projects_link_into(&self, downloads: &Path) -> bool {
        if downloads == self.cache.join(UV_DOWNLOADS) {
            return self.uv_links_to_its_downloads();
        }
        let versions = folders_in(downloads).into_iter().map(|(_, path)| path);
        [downloads.to_path_buf()]
            .into_iter()
            .chain(versions)
            .any(|folder| folder.join(LINKED_PACKAGES).exists())
    }

    fn uv_links_to_its_downloads(&self) -> bool {
        let says = |file: PathBuf, word: &str| {
            fs::read(file).is_ok_and(|text| String::from_utf8_lossy(&text).contains(word))
        };
        env::var_os(UV_LINK_MODE).is_some()
            || says(self.config.join(UV_SETTINGS), LINKED_BY_UV)
            || says(self.root.join(UV_SETTINGS_OF_ALL), LINKED_BY_UV)
            || READ_BY_SHELLS
                .iter()
                .any(|file| says(self.home.join(file), UV_LINK_MODE))
    }

    fn is_a_folder_of_its_own(&self, path: &Path) -> bool {
        path != self.home && path.starts_with(&self.home)
    }

    fn browser(&self, browser: &'static Browser) -> Vec<Place> {
        let mut folders = vec![self.cache.join(browser.cache)];
        if let Some(config) = browser.config.map(|config| self.config.join(config)) {
            folders.extend(CACHES_BESIDE_THE_PROFILES.map(|cache| config.join(cache)));
            for profile in PROFILES.iter().flat_map(|name| matching(&config, name)) {
                folders.extend(CACHES_IN_A_PROFILE.map(|cache| profile.join(cache)));
            }
        }
        folders
            .into_iter()
            .map(|folder| {
                Place::new(folder, Row::BrowserCaches, Some(browser.name)).used_by(browser.programs)
            })
            .collect()
    }

    fn mars_folders(&self) -> Vec<Place> {
        const TIDIED_ITSELF: &str = "mars";
        let own = self.cache.join("mars");
        let builds_mars = own.join("slots").is_dir();
        let mut places: Vec<Place> = folders_in(&own)
            .into_iter()
            .map(|(name, path)| {
                if builds_mars && !KEPT_SMALL_BY_MARS.contains(&name.as_str()) {
                    Place::new(path, Row::MarsBuilds, Some(&name))
                } else {
                    Place::new(path, Row::Logs, Some(TIDIED_ITSELF))
                }
            })
            .collect();
        places.push(Place::new(own, Row::Logs, Some(TIDIED_ITSELF)));
        for tidied in ["mars-media", "thumbnails"] {
            places.push(Place::new(
                self.cache.join(tidied),
                Row::Logs,
                Some(TIDIED_ITSELF),
            ));
        }
        places
    }

    fn what_apps_saved(&self) -> Vec<Place> {
        let sandboxed = self.home.join(".var/app");
        [
            &self.config,
            &self.cache,
            &self.data,
            &self.state,
            &sandboxed,
        ]
        .into_iter()
        .flat_map(|base| {
            let each = folders_in(base)
                .into_iter()
                .map(|(name, path)| Place::new(path, Row::AppData, Some(&name)));
            each.chain([Place::new(base.clone(), Row::AppData, None)])
                .collect::<Vec<_>>()
        })
        .collect()
    }

    fn top_folders(&self) -> Vec<Place> {
        folders_in(&self.home)
            .into_iter()
            .map(|(name, path)| match name.strip_prefix('.') {
                Some("local" | "var") => Place::new(path, Row::AppData, None),
                Some(app) => Place::new(path, Row::AppData, Some(app)),
                None => Place::new(path, Row::Files, Some(&name)).looked_through(Look::ForProjects),
            })
            .collect()
    }
}

const KEPT_SMALL_BY_MARS: [&str; 11] = [
    "clipthumbs",
    "devices",
    "files",
    "inbox",
    "link-send",
    "models",
    "pointers",
    "screenshots",
    "sounds",
    "store",
    "wallpapers",
];

fn folders_in(base: &Path) -> Vec<(String, PathBuf)> {
    let Ok(listing) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut found: Vec<_> = listing
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
        .collect();
    found.sort();
    found
}

fn matching(base: &Path, name: &str) -> Vec<PathBuf> {
    let Some(start) = name.strip_suffix('*') else {
        return vec![base.join(name)];
    };
    folders_in(base)
        .into_iter()
        .filter(|(folder, _)| folder.starts_with(start))
        .map(|(_, path)| path)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const NEVER_SAFE: [&str; 9] = [
        ".cache",
        ".config",
        ".config/chromium/Default",
        ".config/google-chrome/Profile 1",
        ".local/share/Steam/steamapps/compatdata",
        ".mozilla",
        ".zen",
        ".m2",
        ".cargo",
    ];

    fn layout(home: &Path) -> Layout {
        Layout {
            root: home.join("root"),
            home: home.to_path_buf(),
            config: home.join(".config"),
            cache: home.join(".cache"),
            data: home.join(".local/share"),
            state: home.join(".local/state"),
            user_folders: vec![
                (Row::Downloads, home.join("Downloads")),
                (Row::Documents, home.to_path_buf()),
            ],
        }
    }

    #[test]
    fn nothing_a_person_would_miss_lies_in_a_place_called_safe() {
        let home = env::temp_dir().join(format!("mars-places-{}", std::process::id()));
        for folder in NEVER_SAFE {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        let places = layout(&home).places();
        let safe: BTreeSet<_> = places
            .iter()
            .filter(|place| place.row.is_safe())
            .map(|place| place.path.clone())
            .collect();
        assert!(safe.contains(&home.join(".config/google-chrome/Profile 1/Cache")));
        for kept in NEVER_SAFE.map(|folder| home.join(folder)) {
            assert!(
                !safe.iter().any(|folder| kept.starts_with(folder)),
                "{}",
                kept.display()
            );
        }
        assert!(safe.iter().all(|folder| folder.starts_with(&home)));
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn downloads_that_projects_link_into_are_never_safe() {
        let home = env::temp_dir().join(format!("mars-linked-{}", std::process::id()));
        let row_of = |folder: &str| {
            let places = layout(&home).places();
            let path = home.join(folder);
            let place = places.into_iter().find(|place| place.path == path);
            place.unwrap().row
        };
        for (downloads, linked) in [
            (".local/share/pnpm/store", "v11/links/@"),
            (".bun/install/cache", "links"),
        ] {
            fs::create_dir_all(home.join(downloads).join("v11/files")).unwrap();
            assert_eq!(row_of(downloads), Row::ProjectDownloads);
            fs::create_dir_all(home.join(downloads).join(linked)).unwrap();
            assert_eq!(row_of(downloads), Row::CodingTools);
        }
        assert_eq!(row_of(".cache/uv"), Row::ProjectDownloads);
        fs::create_dir_all(home.join(".config/uv")).unwrap();
        fs::write(home.join(".config/uv/uv.toml"), "link-mode = \"symlink\"").unwrap();
        assert_eq!(row_of(".cache/uv"), Row::CodingTools);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_home_that_is_a_link_is_looked_at_where_it_really_is() {
        let moved = layout(Path::new("/home/alice")).moved_to(Path::new("/var/home/alice"));
        assert_eq!(moved.cache, Path::new("/var/home/alice/.cache"));
        assert_eq!(moved.root, Path::new("/home/alice/root"));
        assert_eq!(
            moved.user_folders[0].1,
            Path::new("/var/home/alice/Downloads")
        );
    }

    #[test]
    fn a_user_folder_that_is_the_home_folder_is_no_row() {
        let home = Path::new("/nowhere/alice");
        let places = layout(home).places();
        assert!(places.iter().any(|place| place.row == Row::Downloads));
        assert!(!places.iter().any(|place| place.row == Row::Documents));
        let at_home = places.iter().filter(|place| place.path == home);
        assert_eq!(
            at_home.map(|place| place.row).collect::<Vec<_>>(),
            [Row::Files]
        );
    }
}
