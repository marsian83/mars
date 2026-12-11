use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use super::mime_apps_list::{Group, MimeAppsList};
use super::search_path::Level;
use crate::modules::files::mime::MimeDb;
use crate::util::desktop::{AppIndex, Entry};

const FILE_FIELD_CODES: [char; 4] = ['f', 'F', 'u', 'U'];
const URI_FIELD_CODES: [char; 2] = ['u', 'U'];

#[derive(Debug, Default, PartialEq)]
pub(super) struct Choices {
    pub default: Option<String>,
    pub recommended: Vec<String>,
    pub related: Vec<String>,
    pub named: HashSet<String>,
}

#[derive(Default)]
struct LevelLookup {
    defaults: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
    declaring: HashMap<String, Vec<String>>,
}

impl LevelLookup {
    fn ids(&self, group: Group, mime: &str) -> &[String] {
        let by_type = match group {
            Group::Defaults => &self.defaults,
            Group::Added => &self.added,
            Group::Removed => &self.removed,
        };
        by_type.get(mime).map_or(&[], Vec::as_slice)
    }
}

pub(super) struct Lookup {
    levels: Vec<LevelLookup>,
}

impl Lookup {
    pub(super) fn read(levels: Vec<Level>, apps: &AppIndex, types: &MimeDb) -> io::Result<Lookup> {
        let mut found = Vec::new();
        for level in levels {
            let mut lists = Vec::new();
            for path in &level.lists {
                if let Some(list) = MimeAppsList::read(path).map_err(|error| {
                    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
                })? {
                    lists.push(list);
                }
            }
            found.push(LevelLookup {
                defaults: by_type(&lists, Group::Defaults, types),
                added: by_type(&lists, Group::Added, types),
                removed: by_type(&lists, Group::Removed, types),
                declaring: level
                    .data_dir
                    .as_deref()
                    .map(|data_dir| declaring(data_dir, apps, types))
                    .unwrap_or_default(),
            });
        }
        Ok(Lookup { levels: found })
    }

    #[must_use]
    pub(super) fn user_named_defaults(&self, mime: &str) -> &[String] {
        self.levels
            .first()
            .map_or(&[], |user| user.ids(Group::Defaults, mime))
    }
}

fn by_type(lists: &[MimeAppsList], group: Group, types: &MimeDb) -> HashMap<String, Vec<String>> {
    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    for (key, ids) in lists.iter().flat_map(|list| list.entries(group)) {
        let known = found.entry(types.canonical(key).to_string()).or_default();
        for id in ids {
            if !known.iter().any(|seen| seen == id) {
                known.push(id.to_string());
            }
        }
    }
    found
}

fn declaring(data_dir: &Path, apps: &AppIndex, types: &MimeDb) -> HashMap<String, Vec<String>> {
    let mut declared: HashMap<&str, Vec<(&str, &str)>> = HashMap::new();
    for entry in apps
        .entries()
        .iter()
        .filter(|entry| entry.data_dir == data_dir)
    {
        for key in &entry.mime_types {
            declared
                .entry(types.canonical(key))
                .or_default()
                .push((key.as_str(), entry.id.as_str()));
        }
    }
    declared
        .into_iter()
        .map(|(mime, mut keyed)| {
            keyed.sort_by_key(|(key, _)| *key);
            let ids = keyed.into_iter().map(|(_, id)| id.to_string()).collect();
            (mime.to_string(), ids)
        })
        .collect()
}

pub(super) struct Associations<'read> {
    pub lookup: &'read Lookup,
    pub apps: &'read AppIndex,
    pub types: &'read MimeDb,
}

impl Associations<'_> {
    #[must_use]
    pub(super) fn choices(&self, mime: &str) -> Choices {
        let mut blocked = HashSet::new();
        let mut choices = Choices::default();
        for (at, mime) in self.types.opening_lineage(mime).into_iter().enumerate() {
            let named_defaults = self.listed(Group::Defaults, mime);
            let associated = self.associated(mime, &mut blocked);
            if choices.default.is_none() {
                choices.default = named_defaults
                    .iter()
                    .chain(&associated)
                    .find(|id| self.apps.entry(id).is_some_and(takes_files))
                    .cloned();
            }
            choices.named.extend(named_defaults);
            choices.named.extend(self.listed(Group::Added, mime));
            if at == 0 {
                choices.recommended = associated;
                continue;
            }
            for id in associated {
                if !choices.recommended.contains(&id) && !choices.related.contains(&id) {
                    choices.related.push(id);
                }
            }
        }
        choices
    }

    #[must_use]
    pub(super) fn named_defaults(&self, mime: &str) -> Vec<String> {
        self.listed(Group::Defaults, mime)
    }

    fn listed(&self, group: Group, mime: &str) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for id in self
            .lookup
            .levels
            .iter()
            .flat_map(|level| level.ids(group, mime))
        {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        ids
    }

    fn associated(&self, mime: &str, blocked: &mut HashSet<String>) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        let mut take = |id: &str, blocked: &HashSet<String>| {
            if !blocked.contains(id) && !hits.iter().any(|hit| hit == id) {
                hits.push(id.to_string());
            }
        };
        for level in &self.lookup.levels {
            for id in level.ids(Group::Added, mime) {
                take(id, blocked);
            }
            blocked.extend(level.ids(Group::Removed, mime).iter().cloned());
            for id in level.declaring.get(mime).into_iter().flatten() {
                take(id, blocked);
            }
        }
        hits.retain(|id| self.apps.entry(id).is_some());
        hits
    }
}

#[must_use]
pub(super) fn takes_files(entry: &Entry) -> bool {
    has_field_code(entry, &FILE_FIELD_CODES)
}

#[must_use]
pub(super) fn takes_uris(entry: &Entry) -> bool {
    has_field_code(entry, &URI_FIELD_CODES)
}

fn has_field_code(entry: &Entry, codes: &[char]) -> bool {
    let mut chars = entry.exec.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        match chars.next() {
            Some(code) if codes.contains(&code) => return true,
            Some(_) | None => {}
        }
    }
    false
}
