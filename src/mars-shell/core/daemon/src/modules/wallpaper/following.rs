use std::path::{Path, PathBuf};

use super::depth_files::DepthFiles;
use super::fit::Fit;
use super::kept_favourites;
use super::recolouring::{self, Recipe};
use super::scheme_collections::SchemeCollections;
use super::setting::{
    InEffect, in_effect_with_scheme, picture_cleared, removed, retired_keys_dropped, text_entry,
};
use super::shipped::Shipped;
use super::state::wallpaper_dir;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    DEFAULT_STRENGTH, Entry, Settings, Update, WallpaperSetting,
};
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
    if Shipped::is_shown_by(&now.settings.wallpaper) {
        return shipped_followed(source, files, now).await;
    }
    let Some(fit) = now.fit(&SchemeCollections::published(hub)) else {
        return Ok(None);
    };
    let recoloured = fit.recoloured(&now.settings);
    let decided = Decided {
        files,
        fit,
        recoloured,
    };
    let before = now.settings.wallpaper;
    let Some(original) = &before.original else {
        return Ok(None);
    };
    if !recoloured {
        return decided.original_shown(original, &before).await;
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
    let file = recolouring::recoloured(original, into, &recipe).await?;
    let entries = vec![
        ("file", text_entry(&file)),
        ("made_for", Entry::Text(recipe.made_for())),
    ];
    if decided.written_over(&before, entries).await? {
        return Ok(before.file);
    }
    removed(&file).await;
    Ok(None)
}

async fn shipped_followed(
    source: Option<&Path>,
    files: &SettingsFiles,
    now: InEffect,
) -> Result<Option<PathBuf>, CmdError> {
    let (Some(source), Some(scheme)) = (source, now.scheme) else {
        return Ok(None);
    };
    let recoloured = Fit::MadeForScheme.recoloured(&now.settings);
    let decided = Decided {
        files,
        fit: Fit::MadeForScheme,
        recoloured,
    };
    let Settings {
        theme,
        wallpaper: before,
        ..
    } = now.settings;
    let Some(shipped) = shipped_of(source, scheme).await? else {
        return match &before.original {
            Some(original) if !recoloured => decided.original_shown(original, &before).await,
            _ => Ok(None),
        };
    };
    if !recoloured {
        if before.file.is_none() {
            return Ok(None);
        }
        let shown = decided.written_over(&before, picture_cleared()).await?;
        return Ok(before.file.filter(|_| shown));
    }
    let same_picture = before
        .original
        .as_ref()
        .is_none_or(|original| *original == shipped.picture);
    let recipe = Recipe {
        palette: recolouring::palette(Some(source), &theme).await?,
        strength: if same_picture {
            before.strength
        } else {
            DEFAULT_STRENGTH
        },
    };
    if same_picture && before.made_for == Some(recipe.made_for()) {
        return Ok(None);
    }
    let (file, entries) = shipped_recoloured(&shipped, &recipe).await?;
    if decided.written_over(&before, entries).await? {
        return Ok(Some(before.file.unwrap_or(shipped.picture)));
    }
    removed(&file).await;
    Ok(None)
}

pub(super) async fn shipped_recoloured(
    shipped: &Shipped,
    recipe: &Recipe,
) -> Result<(PathBuf, Vec<(&'static str, Entry)>), CmdError> {
    let folder = wallpaper_dir();
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|error| CmdError::new("failed", format!("{}: {error}", folder.display())))?;
    let into = folder.join(format!("{}.jpg", now_ms()));
    let file = recolouring::recoloured(&shipped.picture, into, recipe).await?;
    let entries = vec![
        ("file", text_entry(&file)),
        ("original", text_entry(&shipped.picture)),
        ("origin", Entry::Text(shipped.origin.clone())),
        ("name", Entry::Absent),
        ("strength", Entry::Number(recipe.strength)),
        ("made_for", Entry::Text(recipe.made_for())),
    ];
    Ok((file, entries))
}

pub(super) async fn shipped_of(source: &Path, scheme: String) -> Result<Option<Shipped>, CmdError> {
    let source = source.to_path_buf();
    tokio::task::spawn_blocking(move || Shipped::of_scheme(&source, &scheme))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))
}

struct Decided<'files> {
    files: &'files SettingsFiles,
    fit: Fit,
    recoloured: bool,
}

impl Decided<'_> {
    async fn original_shown(
        &self,
        original: &Path,
        before: &WallpaperSetting,
    ) -> Result<Option<PathBuf>, CmdError> {
        if before.made_for.is_none() {
            return Ok(None);
        }
        let entries = vec![("file", text_entry(original)), ("made_for", Entry::Absent)];
        let shown = self.written_over(before, entries).await?;
        Ok(before.file.clone().filter(|_| shown))
    }

    async fn written_over(
        &self,
        before: &WallpaperSetting,
        entries: Vec<(&'static str, Entry)>,
    ) -> Result<bool, CmdError> {
        let (fit, recoloured) = (self.fit, self.recoloured);
        let original = before.original.clone();
        let files = self.files.clone();
        let entries = retired_keys_dropped(entries);
        let written = tokio::task::spawn_blocking(move || {
            files.written_in_effect_if(WALLPAPER_TABLE, &entries, |now| {
                now.wallpaper.original == original && fit.recoloured(now) == recoloured
            })
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
        Ok(matches!(written, Update::Written(_)))
    }
}

pub async fn removed_if_unused(files: &SettingsFiles, file: &Path) {
    removed_unless(files, file, kept_favourites::used_or_favourite).await;
}

pub(super) async fn broken_removed(files: &SettingsFiles, file: &Path) {
    removed_unless(files, file, SettingsFiles::uses).await;
}

async fn removed_unless(
    files: &SettingsFiles,
    file: &Path,
    kept: fn(&SettingsFiles, &Path) -> bool,
) {
    let folder = wallpaper_dir();
    if file.parent() != Some(folder.as_path()) {
        return;
    }
    let files = files.clone();
    let checked = file.to_path_buf();
    let keep = tokio::task::spawn_blocking(move || kept(&files, &checked)).await;
    if !matches!(keep, Ok(false)) {
        return;
    }
    removed(file).await;
    if let Some(depth) = DepthFiles::of(file, &folder) {
        depth.removed().await;
    }
}
