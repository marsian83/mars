use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::watch;

use super::depth_files::DepthFiles;
use super::depth_maps;
use super::depth_shown::DepthSeen;
use super::fit::Fit;
use super::names::{origin_of_url, picture_name};
use super::scheme_collections::SchemeCollections;
use super::shipped::Shipped;
use crate::module::Ctx;
use crate::modules::depth::{self, ModelState};
use crate::modules::theme::rendering::theme_dir;
use crate::modules::theme::settings_file::{self, Settings, WallpaperSetting};
use crate::modules::theme::trial::SettingsFiles;
use crate::util::xdg;

const FILE_ORIGIN: &str = "file:";
const WALLPAPER_LINK: &str = "wallpaper";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Busy {
    Working,
    Idle,
}

#[must_use]
pub(super) fn wallpaper_dir() -> PathBuf {
    xdg::state().join("mars/wallpaper")
}

#[must_use]
pub(super) fn folded_wallpaper_dir() -> PathBuf {
    xdg::data().join("mars/wallpaper")
}

fn size_of(file: Option<&Path>) -> u64 {
    file.and_then(|file| fs::metadata(file).ok())
        .map_or(0, |meta| meta.len())
}

fn kept_bytes(setting: &WallpaperSetting) -> u64 {
    let current = size_of(setting.file.as_deref());
    if setting.original == setting.file {
        return current;
    }
    current + size_of(setting.original.as_deref())
}

fn name_of(origin: &str) -> String {
    picture_name(origin.strip_prefix(FILE_ORIGIN).unwrap_or(origin))
}

fn linked_wallpaper() -> Option<PathBuf> {
    let link = theme_dir().join(WALLPAPER_LINK);
    let target = fs::read_link(&link).ok()?;
    Some(link.parent()?.join(target))
}

fn state_of(
    settings: &Settings,
    scheme_collections: &SchemeCollections,
    busy: Busy,
    shipped: Option<&Shipped>,
    depth: &Value,
) -> Value {
    let setting = &settings.wallpaper;
    let origin = setting
        .origin
        .clone()
        .or_else(|| shipped.map(|shipped| shipped.origin.clone()));
    let file = setting
        .file
        .clone()
        .or_else(|| shipped.map(|shipped| shipped.picture.clone()));
    json!({
        "file": file.or_else(linked_wallpaper),
        "name": origin.as_deref().map(name_of),
        "origin": origin,
        "recolour": setting.made_for.is_some(),
        "follow": setting.follow,
        "strength": setting.strength,
        "default_strength": settings_file::DEFAULT_STRENGTH,
        "favourites": favourites_of(setting, scheme_collections),
        "recolours": {
            "made_for_scheme": Fit::MadeForScheme.recoloured(settings),
            "other": Fit::Other.recoloured(settings),
        },
        "busy": busy == Busy::Working,
        "bytes": kept_bytes(setting),
        "depth": depth,
    })
}

fn favourites_of(setting: &WallpaperSetting, scheme_collections: &SchemeCollections) -> Value {
    let schemes: serde_json::Map<String, Value> = setting
        .favourites
        .iter()
        .map(|(scheme, urls)| {
            let pictures: Vec<Value> = urls
                .iter()
                .map(|url| {
                    let origin = origin_of_url(url);
                    json!({
                        "url": url,
                        "name": picture_name(&origin),
                        "made_for": scheme_collections.schemes_made_for(&origin),
                        "origin": origin,
                    })
                })
                .collect();
            (scheme.clone(), json!(pictures))
        })
        .collect();
    Value::Object(schemes)
}

#[derive(Clone)]
pub(super) struct Publisher {
    ctx: Ctx,
    depth_failed_for: watch::Receiver<Option<PathBuf>>,
    scheme_collections: watch::Receiver<Arc<SchemeCollections>>,
}

impl Publisher {
    #[must_use]
    pub(super) fn new(
        ctx: &Ctx,
        depth_failed_for: watch::Receiver<Option<PathBuf>>,
        scheme_collections: watch::Receiver<Arc<SchemeCollections>>,
    ) -> Publisher {
        Publisher {
            ctx: ctx.clone(),
            depth_failed_for,
            scheme_collections,
        }
    }

    #[must_use]
    pub(super) fn scheme_collections(&self) -> Arc<SchemeCollections> {
        Arc::clone(&self.scheme_collections.borrow())
    }

    pub(super) async fn publish(&self, busy: Busy) {
        let files = SettingsFiles::of(&self.ctx.opts.dir);
        let model = depth::published_model_state(&self.ctx.hub);
        let acting = depth_maps::may_run(&self.ctx);
        let failed_for = self.depth_failed_for.borrow().clone();
        let scheme_collections = self.scheme_collections();
        let read = tokio::task::spawn_blocking(move || {
            let shown = Shown {
                model,
                acting,
                failed_for,
                scheme_collections,
            };
            let mut state = shown.state_of(&files.in_effect_or_default(), busy);
            state["saved"] = if files.trying() {
                shown.state_of(
                    &settings_file::settings_or_default(&files.saved),
                    Busy::Idle,
                )
            } else {
                Value::Null
            };
            state
        })
        .await;
        match read {
            Ok(state) => self.ctx.state("wallpaper", state),
            Err(error) => log::warn!("reading the wallpaper's settings: {error}"),
        }
    }
}

struct Shown {
    model: Option<ModelState>,
    acting: bool,
    failed_for: Option<PathBuf>,
    scheme_collections: Arc<SchemeCollections>,
}

impl Shown {
    fn state_of(&self, settings: &Settings, busy: Busy) -> Value {
        let shipped = Shipped::shown_by(settings);
        let depth = DepthSeen {
            model: self.model,
            acting: self.acting,
            folder: &wallpaper_dir(),
            model_file: &depth::model_file(),
            original: settings
                .wallpaper
                .original
                .as_deref()
                .filter(|_| shipped.is_none()),
            shipped: shipped.as_ref().map(|shipped| shipped.picture.as_path()),
            failed_for: self.failed_for.as_deref(),
        }
        .shown();
        state_of(
            settings,
            &self.scheme_collections,
            busy,
            shipped.as_ref(),
            &depth,
        )
    }
}

#[must_use]
pub(super) fn file_origin(path: &Path) -> String {
    format!("{FILE_ORIGIN}{}", path.display())
}

pub(super) fn swept(folder: &Path, in_use: impl Fn(&Path) -> bool) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let files = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file());
    let (used, unused): (Vec<PathBuf>, Vec<PathBuf>) = files.partition(|path| in_use(path));
    let kept_depth: Vec<DepthFiles> = used
        .iter()
        .filter_map(|path| DepthFiles::of(path, folder))
        .collect();
    for path in unused {
        if kept_depth.iter().any(|depth| depth.holds(&path)) {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => log::info!("removed the unused {}", path.display()),
            Err(error) => log::warn!("{}: {error}", path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    #[test]
    fn sweeping_keeps_the_depth_files_of_the_picture_in_use() {
        let folder = env::temp_dir().join(format!("mars-wallpaper-sweep-{}", process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        let names = [
            "1-original.png",
            "1-depth.png",
            "1-depth.json",
            "1-depth.png.1.part",
            "2-original.jpg",
            "2-depth.png",
            "2-depth.json",
        ];
        for name in names {
            fs::write(folder.join(name), "").unwrap();
        }
        let in_use = folder.join("1-original.png");
        swept(&folder, |path| path == in_use);
        let mut left: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["1-depth.json", "1-depth.png", "1-original.png"]);
    }
}
