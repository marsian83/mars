use std::collections::HashMap;
use std::path::PathBuf;

use super::entry::Entry;
use super::{all, current_desktops};

pub(super) const BINARY_PACKAGE_SUFFIX: &str = "-bin";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct App {
    pub name: String,
    pub display_name: String,
    pub icon: Option<String>,
}

impl App {
    pub(super) fn of(entry: &Entry) -> App {
        App {
            name: entry.name.clone(),
            display_name: entry.display_name.clone(),
            icon: entry.icon.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct AppIndex {
    entries: Vec<Entry>,
    exact_ids: HashMap<String, usize>,
    ids: HashMap<String, App>,
    window_classes: HashMap<String, App>,
    short_names: HashMap<String, App>,
    programs: HashMap<String, App>,
}

impl AppIndex {
    #[must_use]
    pub(crate) fn of(entries: &[Entry]) -> AppIndex {
        let desktops = current_desktops();
        let (shown, hidden): (Vec<&Entry>, Vec<&Entry>) = entries
            .iter()
            .partition(|entry| entry.should_show(&desktops));
        let mut index = AppIndex {
            programs: programs_of_one_app(&shown),
            ..AppIndex::default()
        };
        for entry in shown.into_iter().chain(hidden) {
            let id = identity_key(&entry.id);
            index
                .short_names
                .entry(last_dotted_part(&id).to_string())
                .or_insert_with(|| App::of(entry));
            if let Some(wm_class) = &entry.wm_class {
                index
                    .window_classes
                    .entry(wm_class.to_lowercase())
                    .or_insert_with(|| App::of(entry));
            }
            index.ids.entry(id).or_insert_with(|| App::of(entry));
        }
        index.exact_ids = entries
            .iter()
            .enumerate()
            .map(|(at, entry)| (entry.id.clone(), at))
            .collect();
        index.entries = entries.to_vec();
        index
    }

    #[must_use]
    pub(crate) fn entry(&self, id: &str) -> Option<&Entry> {
        self.exact_ids.get(id).map(|&at| &self.entries[at])
    }

    #[must_use]
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    #[must_use]
    pub(crate) fn read(dirs: &[PathBuf], langs: &[String], path: &[PathBuf]) -> AppIndex {
        AppIndex::of(&all(dirs, langs, path))
    }

    #[must_use]
    pub(crate) fn app_for(&self, identifier: &str) -> Option<App> {
        let key = identity_key(identifier);
        if key.is_empty() {
            return None;
        }
        let without_bin = key.strip_suffix(BINARY_PACKAGE_SUFFIX).unwrap_or(&key);
        [key.as_str(), without_bin]
            .into_iter()
            .find_map(|name| self.named(name))
            .cloned()
    }

    fn named(&self, name: &str) -> Option<&App> {
        self.ids
            .get(name)
            .or_else(|| self.window_classes.get(name))
            .or_else(|| self.short_names.get(name))
            .or_else(|| self.ids.get(last_dotted_part(name)))
            .or_else(|| self.programs.get(name))
    }
}

fn programs_of_one_app(shown: &[&Entry]) -> HashMap<String, App> {
    let mut starters: HashMap<String, Vec<&Entry>> = HashMap::new();
    for entry in shown {
        let program = program_name(&entry.executable);
        if !program.is_empty() {
            starters.entry(program).or_default().push(entry);
        }
    }
    starters
        .into_iter()
        .filter_map(|(program, entries)| match entries.as_slice() {
            [only] => Some((program, App::of(only))),
            _ => None,
        })
        .collect()
}

pub(super) fn program_name(executable: &str) -> String {
    executable
        .rsplit('/')
        .next()
        .unwrap_or(executable)
        .to_lowercase()
}

pub(super) fn identity_key(identifier: &str) -> String {
    let trimmed = identifier.trim();
    trimmed
        .strip_suffix(".desktop")
        .unwrap_or(trimmed)
        .to_lowercase()
}

pub(super) fn last_dotted_part(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}
