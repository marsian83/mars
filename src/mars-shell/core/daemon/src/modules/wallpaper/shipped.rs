use std::path::{Component, Path, PathBuf};

use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{Settings, WallpaperSetting};

const SHIPPED_WALLPAPERS: &str = "wallpapers";

fn shipped_folder() -> PathBuf {
    mars_prefix::share().join(SHIPPED_WALLPAPERS)
}

pub(super) struct Shipped {
    pub picture: PathBuf,
    pub origin: String,
}

impl Shipped {
    #[must_use]
    pub(super) fn of_scheme(source: &Path, scheme: &str) -> Option<Shipped> {
        let origin = schemes::default_wallpaper(source, scheme)?;
        let stays_inside = Path::new(&origin)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        let picture = shipped_folder().join(&origin);
        (stays_inside && picture.is_file()).then_some(Shipped { picture, origin })
    }

    #[must_use]
    pub(super) fn is_shown_by(setting: &WallpaperSetting) -> bool {
        match &setting.original {
            Some(original) => original.starts_with(shipped_folder()),
            None => setting.file.is_none(),
        }
    }

    #[must_use]
    pub(super) fn shown_by(settings: &Settings) -> Option<Shipped> {
        let setting = &settings.wallpaper;
        if !Shipped::is_shown_by(setting) {
            return None;
        }
        if let (Some(picture), Some(origin)) = (&setting.original, &setting.origin) {
            return Some(Shipped {
                picture: picture.clone(),
                origin: origin.clone(),
            });
        }
        let source = schemes::source_dir()?;
        let scheme = schemes::chosen_scheme(Some(&source), &settings.theme);
        Shipped::of_scheme(&source, &scheme)
    }
}
