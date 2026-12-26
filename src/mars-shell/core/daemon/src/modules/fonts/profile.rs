use std::path::Path;

use tokio::fs;
use tokio::task;

use super::catalog::Catalog;
use super::font_kind::FontKind;
use super::installing;
use super::runner::CATALOG_FILE;
use super::text_size::TextSize;
use super::yours;
use crate::mailbox::CmdError;
use crate::modules::theme::schemes;
use crate::modules::theme::settings_file::{Entry, FONT_FAMILY, FONT_ID, FONT_SIZE, FontsSetting};
use crate::util::fontconfig;

pub async fn profile_entries(fonts: &FontsSetting) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let needs_catalog = FontKind::ALL.into_iter().any(|kind| {
        kind.chosen(fonts)
            .is_some_and(|choice| !yours::is_picked_id(&choice.id))
    });
    let catalog = if needs_catalog {
        task::spawn_blocking(|| {
            let source = schemes::source_dir()
                .ok_or_else(|| CmdError::unavailable("The font catalog is missing.".into()))?;
            Catalog::read(&source.join(CATALOG_FILE)).map_err(|error| {
                CmdError::unavailable(format!("Reading the font catalog: {error}"))
            })
        })
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))??
    } else {
        Catalog::default()
    };
    entries_in(fonts, &catalog, &installing::fonts_folder()).await
}

pub(super) fn size_entry(size: TextSize) -> Entry {
    if size.is_default() {
        Entry::Absent
    } else {
        Entry::Number(size.factor())
    }
}

pub(super) async fn entries_in(
    fonts: &FontsSetting,
    catalog: &Catalog,
    folder: &Path,
) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let mut entries = vec![(FONT_SIZE, size_entry(fonts.size))];
    for kind in FontKind::ALL {
        let entry = match kind.chosen(fonts) {
            None => Entry::Absent,
            Some(choice) => {
                let installed = installing::kind_folder(folder, kind);
                font_entry(kind, &choice.id, catalog, &installed).await?
            }
        };
        entries.push((kind.as_str(), entry));
    }
    Ok(entries)
}

async fn font_entry(
    kind: FontKind,
    id: &str,
    catalog: &Catalog,
    folder: &Path,
) -> Result<Entry, CmdError> {
    let family = if yours::is_picked_id(id) {
        personal_family(folder, kind, id).await?
    } else {
        let font = catalog.font(kind, id).ok_or_else(|| {
            CmdError::not_found(format!("The profile's {kind} font isn't in this catalog."))
        })?;
        if catalog.default_font(kind) == Some(font) {
            return Ok(Entry::Absent);
        }
        let missing = || {
            CmdError::not_found(format!(
                "Choose {} as your {kind} font in Settings > Fonts before trying this profile.",
                font.family
            ))
        };
        if font.upright_name().is_none() {
            return Err(missing());
        }
        for name in font.file_names() {
            let file = folder.join(name);
            if !fs::symlink_metadata(&file)
                .await
                .is_ok_and(|info| info.is_file())
                || fontconfig::font_family(&file).await.as_deref() != Some(font.family.as_str())
            {
                return Err(missing());
            }
        }
        font.family.clone()
    };
    if family.trim().is_empty()
        || family
            .chars()
            .any(|c| c.is_control() || "<>&\"'{}\\".contains(c))
    {
        return Err(CmdError::bad_request(format!(
            "The {kind} font has an invalid family name."
        )));
    }
    Ok(Entry::TextTable(vec![
        (FONT_ID.to_owned(), id.to_owned()),
        (FONT_FAMILY.to_owned(), family),
    ]))
}

async fn personal_family(folder: &Path, kind: FontKind, id: &str) -> Result<String, CmdError> {
    let missing = || {
        CmdError::not_found(format!(
            "Add or select the profile's personal {kind} font in Settings > Fonts first."
        ))
    };
    if yours::digest(id).is_none() {
        return Err(CmdError::bad_request(format!(
            "Invalid personal {kind} font ID."
        )));
    }
    let folder = folder.to_owned();
    let id = id.to_owned();
    let file = task::spawn_blocking(move || {
        let file = yours::installed_file(&folder, &id)?;
        let hash = yours::content_sha1(&file).ok()?;
        (Some(hash.as_str()) == yours::digest(&id)).then_some(file)
    })
    .await
    .map_err(|error| CmdError::new("internal", error.to_string()))?
    .ok_or_else(missing)?;
    fontconfig::font_family(&file).await.ok_or_else(missing)
}
