use std::collections::HashMap;
use std::path::PathBuf;

use super::entry::Entry;
use super::{all, current_desktops};
use crate::util::steam::game;

pub(super) const BINARY_PACKAGE_SUFFIX: &str = "-bin";

#[derive(Clone, Debug, PartialEq)]
pub struct App {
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
pub struct AppIndex {
    entries: Vec<Entry>,
    exact_ids: HashMap<String, usize>,
    ids: HashMap<String, usize>,
    window_classes: HashMap<String, usize>,
    short_names: HashMap<String, usize>,
    programs: HashMap<String, usize>,
    steam_games: HashMap<String, usize>,
}

impl AppIndex {
    #[must_use]
    pub fn of(entries: &[Entry]) -> AppIndex {
        let desktops = current_desktops();
        let (shown, hidden): (Vec<usize>, Vec<usize>) =
            (0..entries.len()).partition(|&at| entries[at].should_show(&desktops));
        let mut index = AppIndex {
            programs: programs_of_one_app(entries, &shown),
            ..AppIndex::default()
        };
        for at in shown.into_iter().chain(hidden) {
            let entry = &entries[at];
            let id = identity_key(&entry.id);
            index
                .short_names
                .entry(last_dotted_part(&id).to_string())
                .or_insert(at);
            if let Some(wm_class) = &entry.wm_class {
                index
                    .window_classes
                    .entry(wm_class.to_lowercase())
                    .or_insert(at);
            }
            index.ids.entry(id).or_insert(at);
            if let Some(app_id) = game::app_id_of_shortcut(&entry.exec) {
                index.steam_games.entry(app_id.to_string()).or_insert(at);
            }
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
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.exact_ids.get(id).map(|&at| &self.entries[at])
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    #[must_use]
    pub fn read(dirs: &[PathBuf], langs: &[String], path: &[PathBuf]) -> AppIndex {
        AppIndex::of(&all(dirs, langs, path))
    }

    #[must_use]
    pub fn app_for(&self, identifier: &str) -> Option<App> {
        self.entry_for(identifier).map(App::of)
    }

    #[must_use]
    pub fn has_icon(&self, icon: &str) -> bool {
        let listed = |entry: &Entry| entry.icon.as_deref() == Some(icon);
        self.entries.iter().any(listed) || self.entry_for(icon).is_some()
    }

    #[must_use]
    pub fn entry_for(&self, identifier: &str) -> Option<&Entry> {
        self.entry_by(identifier, |name| {
            self.named(name)
                .or_else(|| self.programs.get(name).copied())
                .or_else(|| self.steam_games.get(game::app_id_of_class(name)?).copied())
        })
    }

    #[must_use]
    pub fn started_by(&self, command: &[String]) -> Option<&Entry> {
        let program = command.first()?.rsplit('/').next()?;
        self.entry_by(program, |name| self.named(name)).or_else(|| {
            self.entry_for(program)
                .filter(|app| app.is_started_by(command))
        })
    }

    fn entry_by(&self, identifier: &str, found: impl Fn(&str) -> Option<usize>) -> Option<&Entry> {
        let key = identity_key(identifier);
        if key.is_empty() {
            return None;
        }
        let without_bin = key.strip_suffix(BINARY_PACKAGE_SUFFIX).unwrap_or(&key);
        [key.as_str(), without_bin]
            .into_iter()
            .find_map(found)
            .map(|at| &self.entries[at])
    }

    fn named(&self, name: &str) -> Option<usize> {
        self.ids
            .get(name)
            .or_else(|| self.window_classes.get(name))
            .or_else(|| self.short_names.get(name))
            .or_else(|| self.ids.get(last_dotted_part(name)))
            .copied()
    }
}

fn programs_of_one_app(entries: &[Entry], shown: &[usize]) -> HashMap<String, usize> {
    let mut starters: HashMap<String, Vec<usize>> = HashMap::new();
    for &at in shown {
        let program = program_name(&entries[at].executable);
        if !program.is_empty() {
            starters.entry(program).or_default().push(at);
        }
    }
    starters
        .into_iter()
        .filter_map(|(program, starting)| match starting.as_slice() {
            [only] => Some((program, *only)),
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
