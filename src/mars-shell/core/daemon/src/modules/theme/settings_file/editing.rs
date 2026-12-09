use std::path::Path;

use toml_edit::{Item, Table};

use super::file_access::{document, locked_folder, replace_atomically};
use super::reading::settings_in;
use super::types::{Settings, SettingsError};

#[derive(Clone, Debug, PartialEq)]
pub(in crate::modules) enum Entry {
    Text(String),
    Flag(bool),
    Number(f64),
    Texts(Vec<String>),
    Integer(i64),
    Integers(Vec<(String, i64)>),
    TextTable(Vec<(String, String)>),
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

pub(in crate::modules) fn update_table(
    path: &Path,
    table_name: &str,
    entries: &[(&str, Entry)],
) -> Result<Settings, SettingsError> {
    update_table_if(path, table_name, entries, |_| true).map(|updated| match updated {
        Update::Written(settings) | Update::Unchanged(settings) => settings,
    })
}

pub(in crate::modules) enum Update {
    Written(Settings),
    Unchanged(Settings),
}

pub(in crate::modules) fn update_table_if(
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
pub(in crate::modules) enum WhenMissing<'seed> {
    StartEmpty,
    StartFrom(&'seed Path),
    Leave,
}

pub(in crate::modules) struct Edit<'edit> {
    pub path: &'edit Path,
    pub when_missing: WhenMissing<'edit>,
    pub table_name: &'edit str,
    pub entries: &'edit [(&'edit str, Entry)],
}

pub(in crate::modules) fn edited(
    edit: &Edit<'_>,
    still_wanted: impl FnOnce(&Settings) -> bool,
) -> Result<Update, SettingsError> {
    let Edit {
        path,
        when_missing,
        table_name,
        entries,
    } = *edit;
    let folder_lock = locked_folder(path)?;
    let mut document = match (path.exists(), when_missing) {
        (true, _) | (false, WhenMissing::StartEmpty) => document(path)?,
        (false, WhenMissing::StartFrom(seed)) => document(seed)?,
        (false, WhenMissing::Leave) => return Ok(Update::Unchanged(Settings::default())),
    };
    let before = settings_in(&document);
    if !still_wanted(&before) {
        return Ok(Update::Unchanged(before));
    }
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
    replace_atomically(path, &document.to_string())?;
    drop(folder_lock);
    Ok(Update::Written(settings_in(&document)))
}
