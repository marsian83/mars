use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use super::catalog;
use super::depth_files::ORIGINAL_SUFFIX;
use super::download::{self, MAX_PICTURE_BYTES};
use super::fit::Fit;
use super::following;
use super::kept_favourites;
use super::names::origin_of_url;
use super::recolouring::{self, Recipe};
use super::repo_listings::RepoListings;
use super::scheme_collections::SchemeCollections;
use super::shipped::Shipped;
use super::state::{self, file_origin, wallpaper_dir};
use super::yours;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{
    DEFAULT_STRENGTH, Entry, Settings, SettingsError, WallpaperSetting, YourPicture,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};
use crate::util::now_ms;

const WALLPAPER_TABLE: &str = "wallpaper";
const FAVOURITES_TABLE: &str = "wallpaper.favourites";
const PICTURE_KEYS: [&str; 6] = ["file", "original", "origin", "name", "strength", "made_for"];
const RETIRED_KEYS: [&str; 1] = ["recolour"];
const PICKED_PICTURE_KEYS: [&str; 3] = ["url", "path", "strength"];
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_SIGNATURE: &[u8] = b"\xff\xd8\xff";
const SIGNATURE_BYTES: u64 = 8;
const WEB: &str = "https://";

enum Source {
    Web(String),
    Local(PathBuf),
}

pub(super) struct Request {
    source: Source,
    strength: Option<f64>,
}

pub(super) fn strength_of(value: Option<&Value>) -> Result<Option<f64>, CmdError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|strength| (0.0..=1.0).contains(strength))
            .map(Some)
            .ok_or_else(|| CmdError::bad_request("strength: a number from 0 to 1".into())),
    }
}

impl Request {
    fn from_args(args: &Value) -> Result<Request, CmdError> {
        let text = |key: &str| args.get(key).and_then(Value::as_str);
        let source = match (text("url"), text("path")) {
            (Some(url), None) if url.starts_with(WEB) => Source::Web(url.to_string()),
            (None, Some(path)) if Path::new(path).is_absolute() => {
                Source::Local(PathBuf::from(path))
            }
            _ => {
                return Err(CmdError::bad_request(
                    "url (https) or path (absolute): one of them".into(),
                ));
            }
        };
        Ok(Request {
            source,
            strength: strength_of(args.get("strength"))?,
        })
    }

    fn origin(&self) -> String {
        match &self.source {
            Source::Web(url) => origin_of_url(url),
            Source::Local(path) => file_origin(path),
        }
    }

    async fn kept_as_yours(
        self,
        listed: &[YourPicture],
        stamp: i64,
    ) -> Result<(Request, Option<YourPicture>), CmdError> {
        let Source::Local(chosen) = &self.source else {
            return Ok((self, None));
        };
        let mut picture = yours::kept(chosen, listed, stamp).await?;
        let strength = self.strength.or(picture.strength);
        picture.strength = strength;
        let request = Request {
            source: Source::Local(picture.path.clone()),
            strength,
        };
        Ok((request, Some(picture)))
    }
}

pub(super) enum Pick {
    Picture(Request),
    Shipped,
}

impl Pick {
    pub(super) fn from_args(args: &Value) -> Result<Pick, CmdError> {
        match args.get("shipped") {
            None | Some(Value::Null | Value::Bool(false)) => {
                Request::from_args(args).map(Pick::Picture)
            }
            Some(Value::Bool(true))
                if PICKED_PICTURE_KEYS
                    .iter()
                    .all(|key| args.get(key).is_none()) =>
            {
                Ok(Pick::Shipped)
            }
            Some(_) => Err(CmdError::bad_request(
                "shipped: true, without url, path or strength".into(),
            )),
        }
    }
}

fn not_a_picture() -> CmdError {
    CmdError::new("failed", "Not a JPEG or PNG picture".into())
}

pub(super) async fn picture_extension(file: &Path) -> Result<&'static str, CmdError> {
    let meta = tokio::fs::metadata(file)
        .await
        .map_err(|error| CmdError::new("failed", format!("{}: {error}", file.display())))?;
    if !meta.is_file() {
        return Err(not_a_picture());
    }
    if meta.len() > MAX_PICTURE_BYTES {
        return Err(CmdError::new("failed", "The picture is over 40 MB".into()));
    }
    let mut start = Vec::new();
    tokio::fs::File::open(file)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?
        .take(SIGNATURE_BYTES)
        .read_to_end(&mut start)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    format_of(&start)
}

pub(super) fn format_of(start: &[u8]) -> Result<&'static str, CmdError> {
    if start.starts_with(PNG_SIGNATURE) {
        Ok("png")
    } else if start.starts_with(JPEG_SIGNATURE) {
        Ok("jpg")
    } else {
        Err(not_a_picture())
    }
}

pub(super) async fn removed(file: &Path) {
    if let Err(error) = tokio::fs::remove_file(file).await {
        log::debug!("{}: {error}", file.display());
    }
}

async fn fetched_original(source: &Source, folder: &Path, stamp: i64) -> Result<PathBuf, CmdError> {
    match source {
        Source::Web(url) => downloaded_original(url, folder, stamp).await,
        Source::Local(kept) => linked_original(kept, folder, stamp).await,
    }
}

async fn downloaded_original(url: &str, folder: &Path, stamp: i64) -> Result<PathBuf, CmdError> {
    let part = folder.join(format!("{stamp}.part"));
    let checked = match download::downloaded(url, &part).await {
        Ok(()) => picture_extension(&part).await,
        Err(error) => Err(error),
    };
    let extension = match checked {
        Ok(extension) => extension,
        Err(error) => {
            removed(&part).await;
            return Err(error);
        }
    };
    let stem = kept_favourites::original_stem(url, stamp);
    let original = folder.join(format!("{stem}.{extension}"));
    tokio::fs::rename(&part, &original)
        .await
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    Ok(original)
}

async fn linked_original(kept: &Path, folder: &Path, stamp: i64) -> Result<PathBuf, CmdError> {
    let extension = picture_extension(kept).await?;
    let original = folder.join(format!("{stamp}{ORIGINAL_SUFFIX}.{extension}"));
    let Err(error) = tokio::fs::hard_link(kept, &original).await else {
        return Ok(original);
    };
    log::debug!("linking {}: {error}, copying it", kept.display());
    let part = folder.join(format!("{stamp}.part"));
    let copied = match tokio::fs::copy(kept, &part).await {
        Ok(_) => tokio::fs::rename(&part, &original).await,
        Err(error) => Err(error),
    };
    if let Err(error) = copied {
        removed(&part).await;
        return Err(CmdError::new(
            "failed",
            format!("{}: {error}", kept.display()),
        ));
    }
    Ok(original)
}

fn blocking_failed(error: &tokio::task::JoinError) -> CmdError {
    CmdError::new("internal", error.to_string())
}

fn settings_failed(error: &SettingsError) -> CmdError {
    CmdError::new("failed", error.to_string())
}

pub(super) fn retired_keys_dropped(
    mut entries: Vec<(&'static str, Entry)>,
) -> Vec<(&'static str, Entry)> {
    entries.extend(RETIRED_KEYS.map(|key| (key, Entry::Absent)));
    entries
}

pub(super) async fn written(
    files: &SettingsFiles,
    mode: Mode,
    entries: Vec<(&'static str, Entry)>,
) -> Result<WallpaperSetting, CmdError> {
    let files = files.clone();
    let entries = retired_keys_dropped(entries);
    tokio::task::spawn_blocking(move || files.written(mode, WALLPAPER_TABLE, &entries))
        .await
        .map_err(|error| blocking_failed(&error))?
        .map(|settings| settings.wallpaper)
        .map_err(|error| settings_failed(&error))
}

async fn in_effect_settings(files: &SettingsFiles) -> Result<Settings, CmdError> {
    let files = files.clone();
    tokio::task::spawn_blocking(move || files.read_in_effect())
        .await
        .map_err(|error| blocking_failed(&error))?
        .map_err(|error| settings_failed(&error))
}

pub(super) struct InEffect {
    pub settings: Settings,
    pub scheme: Option<String>,
}

impl InEffect {
    #[must_use]
    pub(super) fn fit(&self, scheme_collections: &SchemeCollections) -> Option<Fit> {
        if Shipped::is_shown_by(&self.settings.wallpaper) {
            return Some(Fit::MadeForScheme);
        }
        let origin = self.settings.wallpaper.origin.as_deref()?;
        let collections = scheme_collections.of_scheme(self.scheme.as_deref()?)?;
        Some(Fit::of(origin, collections))
    }
}

pub(super) async fn in_effect_with_scheme(
    source: Option<&Path>,
    files: &SettingsFiles,
) -> Result<InEffect, CmdError> {
    let files = files.clone();
    let source = source.map(Path::to_path_buf);
    tokio::task::spawn_blocking(move || {
        let settings = files
            .read_in_effect()
            .map_err(|error| settings_failed(&error))?;
        let scheme = source.map(|source| schemes::chosen_scheme(Some(&source), &settings.theme));
        Ok(InEffect { settings, scheme })
    })
    .await
    .map_err(|error| blocking_failed(&error))?
}

pub(super) async fn current_setting(files: &SettingsFiles) -> Result<WallpaperSetting, CmdError> {
    in_effect_settings(files)
        .await
        .map(|settings| settings.wallpaper)
}

pub(super) fn text_entry(path: &Path) -> Entry {
    Entry::Text(path.display().to_string())
}

pub(super) struct Change<'change> {
    pub ctx: &'change Ctx,
    pub source: Option<&'change Path>,
    pub files: &'change SettingsFiles,
    pub mode: Mode,
}

async fn made_file(
    files: &SettingsFiles,
    original: &Path,
    into: PathBuf,
    recipe: Option<&Recipe>,
) -> Result<PathBuf, CmdError> {
    let Some(recipe) = recipe else {
        return Ok(original.to_path_buf());
    };
    let made = recolouring::recoloured(original, into, recipe).await;
    if made.is_err() {
        following::broken_removed(files, original).await;
    }
    made
}

pub(super) fn picture_cleared() -> Vec<(&'static str, Entry)> {
    PICTURE_KEYS.map(|key| (key, Entry::Absent)).to_vec()
}

fn files_of(setting: WallpaperSetting) -> Vec<PathBuf> {
    [setting.file, setting.original]
        .into_iter()
        .flatten()
        .collect()
}

pub(super) enum Picked {
    Changed { replaced: Vec<PathBuf> },
    Kept,
}

impl Change<'_> {
    pub(super) async fn picked(
        &self,
        pick: Pick,
        scheme_collections: &SchemeCollections,
    ) -> Result<(), CmdError> {
        match pick {
            Pick::Picture(request) => self.picture_set(request, scheme_collections).await,
            Pick::Shipped => self.shipped_set().await,
        }
    }

    async fn picture_set(
        &self,
        request: Request,
        scheme_collections: &SchemeCollections,
    ) -> Result<(), CmdError> {
        let source = self.the_source()?;
        let now = in_effect_with_scheme(Some(&source), self.files).await?;
        let collections = now
            .scheme
            .as_deref()
            .and_then(|scheme| scheme_collections.of_scheme(scheme))
            .unwrap_or_default();
        let replaced = self
            .picture_placed(request, now.settings, collections)
            .await?;
        self.applied_then_removed(replaced).await
    }

    async fn shipped_set(&self) -> Result<(), CmdError> {
        let source = self.the_source()?;
        let now = in_effect_with_scheme(Some(&source), self.files).await?;
        let scheme = now.scheme.unwrap_or_default();
        let shipped = self
            .shipped_by(&scheme)
            .await?
            .ok_or_else(|| CmdError::not_found(format!("{scheme} ships no wallpaper")))?;
        match self.shipped_placed(&shipped, now.settings).await? {
            Picked::Changed { replaced } => self.applied_then_removed(replaced).await,
            Picked::Kept => Ok(()),
        }
    }

    async fn applied_then_removed(&self, replaced: Vec<PathBuf>) -> Result<(), CmdError> {
        let applied = self.ctx.hub.ask("theme.apply", json!({})).await;
        applied.map_err(|_| CmdError::unavailable("the theme is restarting".into()))??;
        for old in replaced {
            following::removed_if_unused(self.files, &old).await;
        }
        Ok(())
    }

    fn the_source(&self) -> Result<PathBuf, CmdError> {
        self.source
            .map(Path::to_path_buf)
            .ok_or_else(|| CmdError::unavailable("the theme folder isn't there".into()))
    }

    pub(super) async fn picked_for_scheme(
        &self,
        scheme: &str,
        scheme_collections: &SchemeCollections,
        listings: &RepoListings,
    ) -> Result<Picked, CmdError> {
        let collections = scheme_collections
            .of_scheme(scheme)
            .ok_or_else(|| CmdError::not_found(format!("no scheme {scheme}")))?;
        let in_effect = in_effect_settings(self.files).await?;
        let current = &in_effect.wallpaper;
        let favourite = current.favourites.get(scheme).and_then(|urls| urls.first());
        let url = if let Some(favourite) = favourite {
            favourite.clone()
        } else if let Some(shipped) = self.shipped_by(scheme).await? {
            return self.shipped_placed(&shipped, in_effect).await;
        } else if let Some(collection) = collections.first() {
            match catalog::first_picture(listings, collection).await? {
                Some(url) => url,
                None => return Ok(Picked::Kept),
            }
        } else {
            return Ok(Picked::Kept);
        };
        if !Shipped::is_shown_by(current)
            && current.origin.as_deref() == Some(origin_of_url(&url).as_str())
        {
            return Ok(Picked::Kept);
        }
        let request = Request {
            source: Source::Web(url),
            strength: None,
        };
        let replaced = self.picture_placed(request, in_effect, collections).await?;
        Ok(Picked::Changed { replaced })
    }

    async fn shipped_by(&self, scheme: &str) -> Result<Option<Shipped>, CmdError> {
        match self.source {
            Some(source) => following::shipped_of(source, scheme.to_string()).await,
            None => Ok(None),
        }
    }

    async fn shipped_placed(
        &self,
        shipped: &Shipped,
        in_effect: Settings,
    ) -> Result<Picked, CmdError> {
        if shipped.picture_shown_by(&in_effect.wallpaper) {
            return Ok(Picked::Kept);
        }
        let entries = if Fit::MadeForScheme.recoloured(&in_effect) {
            let recipe = Recipe {
                palette: recolouring::palette(self.source, &in_effect.theme).await?,
                strength: DEFAULT_STRENGTH,
            };
            following::shipped_recoloured(shipped, &recipe).await?.1
        } else {
            picture_cleared()
        };
        written(self.files, self.mode, entries).await?;
        Ok(Picked::Changed {
            replaced: files_of(in_effect.wallpaper),
        })
    }

    async fn picture_placed(
        &self,
        request: Request,
        in_effect: Settings,
        scheme_collections: &[String],
    ) -> Result<Vec<PathBuf>, CmdError> {
        let folder = wallpaper_dir();
        tokio::fs::create_dir_all(&folder)
            .await
            .map_err(|error| CmdError::new("failed", format!("{}: {error}", folder.display())))?;
        let stamp = now_ms();
        let (request, your_picture) = request
            .kept_as_yours(&in_effect.wallpaper.yours, stamp)
            .await?;
        let strength = request.strength.unwrap_or(DEFAULT_STRENGTH);
        let origin = request.origin();
        let recipe = if Fit::of(&origin, scheme_collections).recoloured(&in_effect) {
            Some(Recipe {
                palette: recolouring::palette(self.source, &in_effect.theme).await?,
                strength,
            })
        } else {
            None
        };
        let kept = match &request.source {
            Source::Web(url) => {
                let (url, folder) = (url.clone(), folder.clone());
                let wallpaper = in_effect.wallpaper.clone();
                tokio::task::spawn_blocking(move || {
                    kept_favourites::found(&url, &wallpaper, &folder)
                })
                .await
                .map_err(|error| blocking_failed(&error))?
            }
            Source::Local(_) => None,
        };
        let original = match kept {
            Some(kept) => kept,
            None => fetched_original(&request.source, &folder, stamp).await?,
        };
        let into = folder.join(format!("{stamp}.jpg"));
        let file = made_file(self.files, &original, into, recipe.as_ref()).await?;
        let made_for = recipe.map_or(Entry::Absent, |recipe| Entry::Text(recipe.made_for()));
        let name = your_picture
            .as_ref()
            .map_or(Entry::Absent, |picture| Entry::Text(picture.name.clone()));
        let entries = vec![
            ("file", text_entry(&file)),
            ("original", text_entry(&original)),
            ("origin", Entry::Text(origin)),
            ("name", name),
            ("strength", Entry::Number(strength)),
            ("made_for", made_for),
        ];
        written(self.files, self.mode, entries).await?;
        if let Some(picture) = your_picture {
            yours::put_first(self.files, self.mode, picture).await?;
        }
        Ok(files_of(in_effect.wallpaper))
    }

    pub(super) async fn follow_set(&self, on: bool) -> Result<(), CmdError> {
        written(self.files, self.mode, vec![("follow", Entry::Flag(on))])
            .await
            .map(drop)
    }

    pub(super) async fn strength_set(&self, strength: f64) -> Result<(), CmdError> {
        let origin = in_effect_settings(self.files).await?.wallpaper.origin;
        let entries = vec![("strength", Entry::Number(strength))];
        written(self.files, self.mode, entries).await?;
        match origin {
            Some(origin) => yours::strength_kept(self.files, self.mode, origin, strength).await,
            None => Ok(()),
        }
    }
}

pub(super) async fn favourite_set(
    files: &SettingsFiles,
    scheme: &str,
    url: &str,
    on: bool,
) -> Result<(), CmdError> {
    let mut urls = current_setting(files)
        .await?
        .favourites
        .remove(scheme)
        .unwrap_or_default();
    urls.retain(|kept| kept != url);
    if on {
        urls.insert(0, url.to_string());
    }
    let entry = if urls.is_empty() {
        Entry::Absent
    } else {
        Entry::Texts(urls)
    };
    let files = files.clone();
    let scheme = scheme.to_string();
    tokio::task::spawn_blocking(move || {
        files.written(Mode::Save, FAVOURITES_TABLE, &[(scheme.as_str(), entry)])
    })
    .await
    .map_err(|error| blocking_failed(&error))?
    .map(drop)
    .map_err(|error| settings_failed(&error))
}

pub(super) async fn unused_swept(files: &SettingsFiles) {
    let folder = wallpaper_dir();
    let files = files.clone();
    let swept = tokio::task::spawn_blocking(move || {
        state::swept(&yours::yours_dir(), |file| yours::is_listed(&files, file));
        state::swept(&folder, |file| {
            kept_favourites::used_or_favourite(&files, file)
        });
    });
    if let Err(error) = swept.await {
        log::warn!("sweeping the wallpaper folder: {error}");
    }
}
