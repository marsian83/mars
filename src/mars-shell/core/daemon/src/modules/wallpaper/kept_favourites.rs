use std::fs;
use std::path::{Path, PathBuf};

use mars_fetch::http;
use sha1::{Digest, Sha1};

use super::depth_files::ORIGINAL_SUFFIX;
use crate::modules::theme::settings_file::{self, WallpaperSetting};
use crate::modules::theme::trial::SettingsFiles;

#[must_use]
pub(super) fn original_stem(url: &str, stamp: i64) -> String {
    format!("{stamp}{}", stem_end(url))
}

fn stem_end(url: &str) -> String {
    format!(
        "-{}{ORIGINAL_SUFFIX}",
        http::hex(&Sha1::digest(url.as_bytes()))
    )
}

#[must_use]
fn is_of(file: &Path, url: &str) -> bool {
    file.file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.ends_with(&stem_end(url)))
}

fn is_newest_of(file: &Path, url: &str) -> bool {
    is_of(file, url)
        && file
            .parent()
            .is_some_and(|folder| newest_of(url, folder).as_deref() == Some(file))
}

fn favourite_urls(wallpaper: &WallpaperSetting) -> impl Iterator<Item = &String> {
    wallpaper.favourites.values().flatten()
}

#[must_use]
pub(super) fn found(url: &str, wallpaper: &WallpaperSetting, folder: &Path) -> Option<PathBuf> {
    if !favourite_urls(wallpaper).any(|favourite| favourite == url) {
        return None;
    }
    newest_of(url, folder)
}

fn newest_of(url: &str, folder: &Path) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_of(path, url))
        .max()
}

#[must_use]
pub(super) fn used_or_favourite(files: &SettingsFiles, file: &Path) -> bool {
    files.uses(file)
        || settings_file::read_settings(&files.saved).map_or(true, |settings| {
            favourite_urls(&settings.wallpaper).any(|url| is_newest_of(file, url))
        })
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;

    #[test]
    fn only_the_newest_copy_of_a_favourite_is_kept_besides_the_one_in_use() {
        let folder = env::temp_dir().join(format!("mars-kept-favourites-{}", process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        let url = "https://example.org/a.png";
        let copy = |stamp| folder.join(format!("{}.png", original_stem(url, stamp)));
        for stamp in [1, 2, 3] {
            fs::write(copy(stamp), "").unwrap();
        }
        let files = SettingsFiles {
            saved: folder.join("settings.toml"),
            trial: folder.join("trial.toml"),
        };
        let settings = format!(
            "[wallpaper]\noriginal = \"{}\"\n[wallpaper.favourites]\nember = [\"{url}\"]\n",
            copy(1).display()
        );
        fs::write(&files.saved, settings).unwrap();
        let kept = [1, 2, 3].map(|stamp| used_or_favourite(&files, &copy(stamp)));
        fs::remove_dir_all(&folder).ok();
        assert_eq!(kept, [true, false, true]);
    }
}
