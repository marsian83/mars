use std::collections::{HashMap, HashSet};

use super::chords::chord_of;
use super::registry::Shortcut;

const DIRECTIONS: [&str; 4] = ["left", "right", "up", "down"];

pub(super) struct Listed {
    pub(super) group: String,
    pub(super) description: String,
    pub(super) demo: String,
    pub(super) modifiers: Vec<String>,
    pub(super) keys: Vec<String>,
    pub(super) configs: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Family {
    group: String,
    stem: String,
    modifiers: Vec<String>,
}

pub(super) fn listed_of(shortcut: &Shortcut) -> Option<Listed> {
    let config = shortcut.keys.first()?;
    let chord = chord_of(config)?;
    Some(Listed {
        group: shortcut.group.clone(),
        description: shortcut.description.clone(),
        demo: shortcut.demo.clone(),
        modifiers: chord.modifiers,
        keys: chord.keys,
        configs: vec![config.clone()],
    })
}

pub(super) fn family_stem(description: &str) -> Option<&str> {
    let (stem, last) = description.rsplit_once(' ')?;
    let varies = last.parse::<u32>().is_ok() || DIRECTIONS.contains(&last);
    varies.then_some(stem)
}

fn family_of(listed: &Listed) -> Option<Family> {
    let single_keys = listed.keys.iter().all(|k| k.chars().count() == 1);
    let stem = family_stem(&listed.description).filter(|_| single_keys)?;
    Some(Family {
        group: listed.group.clone(),
        stem: stem.to_string(),
        modifiers: listed.modifiers.clone(),
    })
}

pub(super) fn folded(listed: Vec<Listed>) -> Vec<Listed> {
    let mut keys_of: HashMap<Family, HashSet<&str>> = HashMap::new();
    for one in &listed {
        if let Some(family) = family_of(one) {
            keys_of
                .entry(family)
                .or_default()
                .extend(one.keys.iter().map(String::as_str));
        }
    }
    let sizes: HashMap<Family, usize> = keys_of
        .into_iter()
        .map(|(f, keys)| (f, keys.len()))
        .collect();
    let mut kept: Vec<Listed> = Vec::new();
    let mut placed: HashMap<Family, usize> = HashMap::new();
    for one in listed {
        let Some(family) = family_of(&one).filter(|f| sizes[f] > 1) else {
            kept.push(one);
            continue;
        };
        if let Some(&at) = placed.get(&family) {
            let into = &mut kept[at];
            for key in one.keys {
                if !into.keys.contains(&key) {
                    into.keys.push(key);
                }
            }
            into.configs.extend(one.configs);
            continue;
        }
        placed.insert(family.clone(), kept.len());
        kept.push(Listed {
            description: family.stem,
            ..one
        });
    }
    kept
}
