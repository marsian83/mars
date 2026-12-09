use std::collections::HashMap;

use serde::Serialize;

use super::chords::{caps_of, chords_of, folded_chords, keys_cap, member_range};
use super::listed::{Listed, family_stem, folded, listed_of};
use super::registry::{Registry, Shortcut, State};
use crate::modules::hypr::key_combo::Combo;
use crate::modules::hypr::shortcuts::store::Mine;
use crate::modules::hypr::shortcuts::store::Run;

#[derive(Serialize, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub(super) name: String,
    pub(super) bindings: Vec<Binding>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub(super) description: String,
    pub(super) combos: Vec<Vec<String>>,
    pub(super) demo: String,
    pub(super) id: Option<String>,
    pub(super) keys: Vec<String>,
    pub(super) defaults: Vec<Vec<String>>,
    pub(super) state: State,
    pub(super) editable: bool,
    pub(super) family: Option<String>,
    pub(super) family_modifiers: Option<String>,
    pub(super) taken_by: Option<String>,
    pub(super) added: Option<AddedDetail>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub(super) struct AddedDetail {
    pub(super) name: String,
    #[serde(flatten)]
    pub(super) run: AddedRun,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum AddedRun {
    App(String),
    Command(String),
}

struct Row {
    group: String,
    binding: Binding,
}

#[must_use]
pub(crate) fn groups(registry: &Registry, mine: &Mine) -> Vec<Group> {
    let mut rows: Vec<Row> = families(registry)
        .into_iter()
        .map(|members| identified_row(&members, registry, mine))
        .collect();
    let listed: Vec<Listed> = registry
        .shortcuts
        .iter()
        .filter(|shortcut| shortcut.id.is_none())
        .filter_map(listed_of)
        .collect();
    rows.extend(folded(listed).into_iter().map(listed_row));
    gathered(rows)
}

fn families(registry: &Registry) -> Vec<Vec<&Shortcut>> {
    let mut families: Vec<Vec<&Shortcut>> = Vec::new();
    let mut at_of: HashMap<&str, usize> = HashMap::new();
    for shortcut in registry.shortcuts.iter().filter(|s| s.id.is_some()) {
        let Some(family) = shortcut.family.as_deref() else {
            families.push(vec![shortcut]);
            continue;
        };
        let at = *at_of.entry(family).or_insert_with(|| {
            families.push(Vec::new());
            families.len() - 1
        });
        families[at].push(shortcut);
    }
    families
}

fn identified_row(members: &[&Shortcut], registry: &Registry, mine: &Mine) -> Row {
    let first = members[0];
    let family = first.family.as_deref();
    let id = family.map_or_else(|| first.id.clone(), |family| Some(family.to_string()));
    let keys: Vec<String> = members.iter().flat_map(|m| m.keys.clone()).collect();
    let defaults: Vec<String> = members.iter().flat_map(|m| m.defaults.clone()).collect();
    let state = combined(members);
    let kept = members.iter().any(|m| m.kept);
    let pointer = members.iter().any(|m| m.pointer);
    let description = first.description.as_str();
    let description = match family {
        Some(_) => family_stem(description).unwrap_or(description),
        None => description,
    };
    let caps = |combos: &[String]| {
        let chords = chords_of(combos);
        caps_of(if family.is_some() {
            folded_chords(chords)
        } else {
            chords
        })
    };
    let shown_keys = if keys.is_empty() { &defaults } else { &keys };
    Row {
        group: first.group.clone(),
        binding: Binding {
            description: description.to_string(),
            combos: caps(&keys),
            demo: first.demo.clone(),
            defaults: caps(&defaults),
            state,
            editable: !pointer && !kept,
            family: family.and_then(|_| member_range(shown_keys)),
            family_modifiers: family.and_then(|_| keys.first().and_then(|k| modifiers_of(k))),
            taken_by: (state == State::Taken)
                .then(|| taken_by(&defaults, members, registry))
                .flatten(),
            added: (state == State::Added)
                .then(|| id.as_deref().and_then(|id| added_detail(id, mine)))
                .flatten(),
            id,
            keys,
        },
    }
}

fn combined(members: &[&Shortcut]) -> State {
    let first = members[0].state;
    if members.iter().all(|m| m.state == first) {
        return first;
    }
    if members.iter().any(|m| m.state == State::Taken) {
        State::Taken
    } else {
        State::Changed
    }
}

fn taken_by(defaults: &[String], members: &[&Shortcut], registry: &Registry) -> Option<String> {
    let member = |s: &Shortcut| members.iter().any(|m| m.id == s.id);
    let holder = registry
        .shortcuts
        .iter()
        .filter(|s| s.id.is_some() && !member(s))
        .find(|s| s.keys.iter().any(|key| defaults.contains(key)))
        .map(|s| s.description.clone());
    holder.or_else(|| {
        registry
            .others
            .iter()
            .find(|(combo, _)| defaults.contains(combo))
            .map(|(_, name)| name.clone())
    })
}

fn added_detail(id: &str, mine: &Mine) -> Option<AddedDetail> {
    let added = mine.added(id)?;
    let run = match &added.run {
        Run::App(app) => AddedRun::App(app.clone()),
        Run::Command(command) => AddedRun::Command(command.clone()),
    };
    Some(AddedDetail {
        name: added.name.clone(),
        run,
    })
}

fn modifiers_of(config: &str) -> Option<String> {
    Combo::parsed(config).map(|combo| combo.modifiers.to_string())
}

fn listed_row(one: Listed) -> Row {
    let mut combo = one.modifiers;
    combo.push(keys_cap(&one.keys));
    Row {
        group: one.group,
        binding: Binding {
            description: one.description,
            combos: vec![combo.clone()],
            demo: one.demo,
            id: None,
            keys: one.configs,
            defaults: vec![combo],
            state: State::Default,
            editable: false,
            family: None,
            family_modifiers: None,
            taken_by: None,
            added: None,
        },
    }
}

fn gathered(rows: Vec<Row>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for Row { group, binding } in rows {
        let at = if let Some(at) = groups.iter().position(|g| g.name == group) {
            at
        } else {
            groups.push(Group {
                name: group,
                bindings: vec![],
            });
            groups.len() - 1
        };
        let bindings = &mut groups[at].bindings;
        let same = bindings.iter_mut().find(|b| {
            b.id.is_none() && binding.id.is_none() && b.description == binding.description
        });
        match same {
            Some(same) => same.absorb(binding),
            None => bindings.push(binding),
        }
    }
    groups
}

impl Binding {
    fn absorb(&mut self, other: Binding) {
        for combo in other.combos {
            if !self.combos.contains(&combo) {
                self.combos.push(combo.clone());
                self.defaults.push(combo);
            }
        }
        for key in other.keys {
            if !self.keys.contains(&key) {
                self.keys.push(key);
            }
        }
    }
}
