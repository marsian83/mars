use std::path::{Path, PathBuf};

use super::depth_files::DepthFiles;
use super::recolouring::{self, Recipe};
use super::scheme_collections::SchemeCollections;
use super::setting::{in_effect_with_scheme, removed, retired_keys_dropped, text_entry};
use super::state::wallpaper_dir;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{Entry, Update, WallpaperSetting};
use crate::modules::theme::trial::SettingsFiles;
use crate::util::now_ms;

const WALLPAPER_TABLE: &str = "wallpaper";

pub(super) async fn shows_unwanted_recolour(
    source: Option<&Path>,
    files: &SettingsFiles,
    scheme_collections: &SchemeCollections,
) -> Result<bool, CmdError> {
    let now = in_effect_with_scheme(source, files).await?;
    let original_wanted = now
        .fit(scheme_collections)
        .is_some_and(|fit| !fit.recoloured(&now.settings));
    Ok(original_wanted && now.settings.wallpaper.made_for.is_some())
}

pub async fn recoloured_to_scheme(
    hub: &Hub,
    source: Option<&Path>,
    files: &SettingsFiles,
) -> Result<Option<PathBuf>, CmdError> {
    let now = in_effect_with_scheme(source, files).await?;
    let Some(fit) = now.fit(&SchemeCollections::published(hub)) else {
        return Ok(None);
    };
    let recoloured = fit.recoloured(&now.settings);
    let before = now.settings.wallpaper;
    let Some(original) = before.original.clone() else {
        return Ok(None);
    };
    if !recoloured {
        return original_shown(files, &original, before).await;
    }
    let made_before = before.made_for.as_deref().and_then(Recipe::from_made_for);
    let palette = if before.follow {
        recolouring::palette(source, &now.settings.theme).await?
    } else if let Some(made) = &made_before {
        made.palette.clone()
    } else {
        return Ok(None);
    };
    let recipe = Recipe {
        palette,
        strength: before.strength,
    };
    if made_before.as_ref() == Some(&recipe) {
        return Ok(None);
    }
    let into = wallpaper_dir().join(format!("{}.jpg", now_ms()));
    let file = recolouring::recoloured(&original, into, &recipe).await?;
    let entries = vec![
        ("file", text_entry(&file)),
        ("made_for", Entry::Text(recipe.made_for())),
    ];
    if written_over(files, &original, entries).await? {
        return Ok(before.file);
    }
    removed(&file).await;
    Ok(None)
}

async fn original_shown(
    files: &SettingsFiles,
    original: &Path,
    before: WallpaperSetting,
) -> Result<Option<PathBuf>, CmdError> {
    if before.made_for.is_none() {
        return Ok(None);
    }
    let entries = vec![("file", text_entry(original)), ("made_for", Entry::Absent)];
    let shown = written_over(files, original, entries).await?;
    Ok(before.file.filter(|_| shown))
}

async fn written_over(
    files: &SettingsFiles,
    original: &Path,
    entries: Vec<(&'static str, Entry)>,
) -> Result<bool, CmdError> {
    let kept_original = original.to_path_buf();
    let files = files.clone();
    let entries = retired_keys_dropped(entries);
    let written = tokio::task::spawn_blocking(move || {
        files.written_in_effect_if(WALLPAPER_TABLE, &entries, |now| {
            now.wallpaper.original.as_ref() == Some(&kept_original)
        })
    })
    .await
    .map_err(|error| CmdError::new("internal", error.to_string()))?
    .map_err(|error| CmdError::new("failed", error.to_string()))?;
    Ok(matches!(written, Update::Written(_)))
}

pub async fn removed_if_unused(files: &SettingsFiles, file: &Path) {
    let folder = wallpaper_dir();
    if file.parent() != Some(folder.as_path()) {
        return;
    }
    let files = files.clone();
    let checked = file.to_path_buf();
    let in_use = tokio::task::spawn_blocking(move || files.uses(&checked)).await;
    if !matches!(in_use, Ok(false)) {
        return;
    }
    removed(file).await;
    if let Some(depth) = DepthFiles::of(file, &folder) {
        depth.removed().await;
    }
}
