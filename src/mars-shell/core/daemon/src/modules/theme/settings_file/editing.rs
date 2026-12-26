use std::os::fd::OwnedFd;
use std::path::Path;

use toml_edit::{DocumentMut, Item, Table};

use super::file_access::{document, locked_folder, replace_atomically};
use super::keys::{YOUR_PICTURE_NAME, YOUR_PICTURE_PATH, YOUR_PICTURE_STRENGTH};
use super::reading::settings_in;
use super::types::{Settings, SettingsError, YourPicture};

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Text(String),
    Flag(bool),
    Number(f64),
    Texts(Vec<String>),
    Integer(i64),
    Integers(Vec<(String, i64)>),
    TextTable(Vec<(String, String)>),
    InlineTables(Vec<Vec<(String, Entry)>>),
    Table(Vec<(String, Entry)>),
    Absent,
}

fn entry_item(entry: &Entry) -> Option<Item> {
    Some(match entry {
        Entry::Text(text) => toml_edit::value(text.as_str()),
        Entry::Flag(flag) => toml_edit::value(*flag),
        Entry::Number(number) => toml_edit::value(*number),
        Entry::Texts(texts) => {
            let list: toml_edit::Array = texts.iter().map(String::as_str).collect();
            toml_edit::value(list)
        }
        Entry::Integer(integer) => toml_edit::value(*integer),
        Entry::Integers(integers) => {
            let mut numbers = Table::new();
            for (name, integer) in integers {
                numbers.insert(name, toml_edit::value(*integer));
            }
            Item::Table(numbers)
        }
        Entry::TextTable(texts) => {
            let mut named = Table::new();
            for (name, text) in texts {
                named.insert(name, toml_edit::value(text.as_str()));
            }
            Item::Table(named)
        }
        Entry::InlineTables(tables) => {
            let list: toml_edit::Array =
                tables.iter().map(Vec::as_slice).map(inline_table).collect();
            toml_edit::value(list)
        }
        Entry::Table(entries) => {
            let mut nested = Table::new();
            for (name, entry) in entries {
                if let Some(item) = entry_item(entry) {
                    nested.insert(name, item);
                }
            }
            Item::Table(nested)
        }
        Entry::Absent => return None,
    })
}

fn inline_table(entries: &[(String, Entry)]) -> toml_edit::InlineTable {
    let mut named = toml_edit::InlineTable::new();
    for (name, entry) in entries {
        if let Some(value) = entry_item(entry).and_then(|item| item.into_value().ok()) {
            named.insert(name.as_str(), value);
        }
    }
    named
}

#[must_use]
pub fn your_pictures_entry(pictures: &[YourPicture]) -> Entry {
    if pictures.is_empty() {
        return Entry::Absent;
    }
    let tables = pictures
        .iter()
        .map(|picture| {
            vec![
                (
                    YOUR_PICTURE_PATH.to_string(),
                    Entry::Text(picture.path.display().to_string()),
                ),
                (
                    YOUR_PICTURE_NAME.to_string(),
                    Entry::Text(picture.name.clone()),
                ),
                (
                    YOUR_PICTURE_STRENGTH.to_string(),
                    picture.strength.map_or(Entry::Absent, Entry::Number),
                ),
            ]
        })
        .collect();
    Entry::InlineTables(tables)
}

pub fn update_table(
    path: &Path,
    table_name: &str,
    entries: &[(&str, Entry)],
) -> Result<Settings, SettingsError> {
    update_table_if(path, table_name, entries, |_| true).map(|updated| match updated {
        Update::Written(settings) | Update::Unchanged(settings) => settings,
    })
}

pub enum Update {
    Written(Settings),
    Unchanged(Settings),
}

pub fn update_table_if(
    path: &Path,
    table_name: &str,
    entries: &[(&str, Entry)],
    still_wanted: impl FnOnce(&Settings) -> bool,
) -> Result<Update, SettingsError> {
    let edit = Edit {
        path,
        when_missing: WhenMissing::StartEmpty,
        table_name,
        entries,
    };
    edited(&edit, still_wanted)
}

#[derive(Clone, Copy)]
pub enum WhenMissing<'seed> {
    StartEmpty,
    StartFrom(&'seed Path),
    Leave,
}

pub struct Edit<'edit> {
    pub path: &'edit Path,
    pub when_missing: WhenMissing<'edit>,
    pub table_name: &'edit str,
    pub entries: &'edit [(&'edit str, Entry)],
}

struct Opened {
    folder_lock: OwnedFd,
    document: DocumentMut,
}

fn opened(path: &Path, when_missing: WhenMissing<'_>) -> Result<Option<Opened>, SettingsError> {
    let folder_lock = locked_folder(path)?;
    let document = match (path.exists(), when_missing) {
        (true, _) | (false, WhenMissing::StartEmpty) => document(path)?,
        (false, WhenMissing::StartFrom(seed)) => document(seed)?,
        (false, WhenMissing::Leave) => return Ok(None),
    };
    Ok(Some(Opened {
        folder_lock,
        document,
    }))
}

fn entries_written(
    document: &mut DocumentMut,
    path: &Path,
    table_name: &str,
    entries: &[(&str, Entry)],
) -> Result<Settings, SettingsError> {
    apply_entries(document, path, table_name, entries)?;
    replace_atomically(path, &document.to_string())?;
    Ok(settings_in(document))
}

fn apply_entries(
    document: &mut DocumentMut,
    path: &Path,
    table_name: &str,
    entries: &[(&str, Entry)],
) -> Result<(), SettingsError> {
    let not_a_table = || SettingsError::NotATable {
        path: path.to_path_buf(),
        name: table_name.to_string(),
    };
    let mut table = document.as_table_mut();
    for part in table_name.split('.') {
        table = table
            .entry(part)
            .or_insert_with(toml_edit::table)
            .as_table_mut()
            .ok_or_else(not_a_table)?;
    }
    for (key, entry) in entries {
        match entry_item(entry) {
            Some(item) => table.insert(key, item),
            None => table.remove(key),
        };
    }
    Ok(())
}

pub fn start_trial(
    saved: &Path,
    trial: &Path,
    tables: &[(&str, &[(&str, Entry)])],
) -> Result<bool, SettingsError> {
    let lock = locked_folder(trial)?;
    if trial.exists() {
        return Ok(false);
    }
    let mut snapshot = document(saved)?;
    for (table, entries) in tables {
        apply_entries(&mut snapshot, saved, table, entries)?;
    }
    replace_atomically(trial, &snapshot.to_string())?;
    drop(lock);
    Ok(true)
}

pub fn edited(
    edit: &Edit<'_>,
    still_wanted: impl FnOnce(&Settings) -> bool,
) -> Result<Update, SettingsError> {
    let Some(mut opened) = opened(edit.path, edit.when_missing)? else {
        return Ok(Update::Unchanged(Settings::default()));
    };
    let before = settings_in(&opened.document);
    if !still_wanted(&before) {
        return Ok(Update::Unchanged(before));
    }
    let after = entries_written(
        &mut opened.document,
        edit.path,
        edit.table_name,
        edit.entries,
    )?;
    drop(opened.folder_lock);
    Ok(Update::Written(after))
}

pub fn edited_from(
    path: &Path,
    when_missing: WhenMissing<'_>,
    table_name: &str,
    entries_of: impl FnOnce(&Settings) -> Option<Vec<(&'static str, Entry)>>,
) -> Result<Update, SettingsError> {
    let Some(mut opened) = opened(path, when_missing)? else {
        return Ok(Update::Unchanged(Settings::default()));
    };
    let before = settings_in(&opened.document);
    let Some(entries) = entries_of(&before) else {
        return Ok(Update::Unchanged(before));
    };
    let after = entries_written(&mut opened.document, path, table_name, &entries)?;
    drop(opened.folder_lock);
    Ok(Update::Written(after))
}
