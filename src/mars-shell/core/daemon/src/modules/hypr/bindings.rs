use std::collections::HashMap;
use std::collections::HashSet;
use std::io;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use tokio::fs;

use super::gesture::Gesture;
use super::key_combo::{Combo, KeyCombo};
use super::shortcuts::store::Mine;
use super::shortcuts::store::Run;
use super::socket;
use super::socket::LuaVerb;
use crate::util::py;

const UNGROUPED: &str = "Other";
const DIRECTIONS: [&str; 4] = ["left", "right", "up", "down"];
const SPELLED_OUT_KEYS_MAX: usize = 4;
const KEY_RANGE: &str = "…";
const DONE: &str = "ok";
const FIELD_SEPARATOR: char = '\t';
const DEFAULTS_SEPARATOR: char = ' ';
const KEPT: &str = "kept";
const POINTER_KEYS: [&str; 2] = ["mouse", "gesture:"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum State {
    Default,
    Changed,
    Off,
    Added,
    Taken,
}

impl State {
    fn named(text: &str) -> Option<State> {
        match text {
            "default" => Some(State::Default),
            "changed" => Some(State::Changed),
            "off" => Some(State::Off),
            "added" => Some(State::Added),
            "taken" => Some(State::Taken),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Shortcut {
    pub(super) id: Option<String>,
    pub(super) group: String,
    pub(super) description: String,
    pub(super) demo: String,
    pub(super) keys: Vec<String>,
    pub(super) defaults: Vec<String>,
    pub(super) state: State,
    pub(super) family: Option<String>,
    pub(super) pointer: bool,
    pub(super) kept: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Registry {
    pub(super) shortcuts: Vec<Shortcut>,
    pub(super) others: Vec<(String, String)>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub(super) struct Group {
    name: String,
    bindings: Vec<Binding>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct Binding {
    description: String,
    combos: Vec<Vec<String>>,
    demo: String,
    id: Option<String>,
    keys: Vec<String>,
    defaults: Vec<Vec<String>>,
    state: State,
    editable: bool,
    family: Option<String>,
    family_modifiers: Option<String>,
    taken_by: Option<String>,
    added: Option<AddedDetail>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
struct AddedDetail {
    name: String,
    #[serde(flatten)]
    run: AddedRun,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum AddedRun {
    App(String),
    Command(String),
}

struct Row {
    group: String,
    binding: Binding,
}

struct Listed {
    group: String,
    description: String,
    demo: String,
    modifiers: Vec<String>,
    keys: Vec<String>,
    configs: Vec<String>,
}

struct Chord {
    modifiers: Vec<String>,
    keys: Vec<String>,
}

struct Tag<'a> {
    keys: &'a str,
    group: &'a str,
    demo: &'a str,
    description: Option<&'a str>,
    ident: Option<Ident<'a>>,
}

struct Ident<'a> {
    id: &'a str,
    state: State,
    defaults: &'a str,
    family: Option<&'a str>,
    kept: bool,
}

impl<'a> Tag<'a> {
    fn of(line: &'a str) -> Option<Tag<'a>> {
        let mut fields = line.split(FIELD_SEPARATOR);
        let keys = fields.next()?;
        let group = fields.next()?;
        let demo = fields.next().unwrap_or_default();
        let description = fields.next();
        let ident = match fields.next().filter(|id| !id.is_empty()) {
            Some(id) => Some(Ident {
                id,
                state: State::named(fields.next()?)?,
                defaults: fields.next().unwrap_or_default(),
                family: fields.next().filter(|family| !family.is_empty()),
                kept: fields.next() == Some(KEPT),
            }),
            None => None,
        };
        Some(Tag {
            keys,
            group,
            demo,
            description,
            ident,
        })
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Family {
    group: String,
    stem: String,
    modifiers: Vec<String>,
}

pub(super) async fn registry() -> io::Result<Registry> {
    let path = mars_core_proto::paths::runtime_dir()
        .join(format!("mars-binding-groups-{}.tsv", fastrand::u64(..)));
    let (binds, groups) = tokio::join!(socket::query("binds"), written_groups(&path));
    Ok(registry_of(&binds?, &groups?))
}

async fn written_groups(path: &Path) -> io::Result<String> {
    let code = format!(
        "mars_write_binding_groups({})",
        Value::from(path.to_string_lossy())
    );
    let answer = socket::lua(LuaVerb::Eval, &code).await?;
    if answer != DONE {
        return Err(io::Error::other(answer));
    }
    let groups = fs::read_to_string(path).await?;
    fs::remove_file(path).await?;
    Ok(groups)
}

fn registry_of(binds: &Value, groups: &str) -> Registry {
    let tags: Vec<Tag> = groups.lines().filter_map(Tag::of).collect();
    let mut shortcuts = identified(&tags);
    let owned: HashSet<String> = shortcuts.iter().flat_map(|s| s.keys.clone()).collect();
    let tag_of: HashMap<&str, &Tag> = tags
        .iter()
        .filter(|tag| tag.ident.is_none())
        .map(|tag| (tag.keys, tag))
        .collect();
    let mut others = Vec::new();
    for bind in binds.as_array().into_iter().flatten() {
        let Some(combo) = KeyCombo::of(bind) else {
            continue;
        };
        if owned.contains(&combo.config) {
            continue;
        }
        shortcuts.extend(described(bind, &combo, &tag_of));
        others.push((combo.config, name_of(bind)));
    }
    let gestures = tags.iter().filter(|tag| tag.ident.is_none());
    shortcuts.extend(gestures.filter_map(gesture_shortcut));
    Registry { shortcuts, others }
}

fn identified(tags: &[Tag]) -> Vec<Shortcut> {
    let mut shortcuts: Vec<Shortcut> = Vec::new();
    let mut at_of: HashMap<&str, usize> = HashMap::new();
    for tag in tags {
        let Some(ident) = &tag.ident else {
            continue;
        };
        let at = *at_of.entry(ident.id).or_insert_with(|| {
            shortcuts.push(identified_one(tag, ident));
            shortcuts.len() - 1
        });
        let keys = &mut shortcuts[at].keys;
        if !tag.keys.is_empty() && !keys.iter().any(|key| key == tag.keys) {
            keys.push(tag.keys.to_string());
        }
    }
    shortcuts
}

fn identified_one(tag: &Tag, ident: &Ident) -> Shortcut {
    let defaults: Vec<String> = ident
        .defaults
        .split(DEFAULTS_SEPARATOR)
        .filter(|combo| !combo.is_empty())
        .map(str::to_string)
        .collect();
    let pointer = on_pointer(tag.keys) || defaults.iter().any(|combo| on_pointer(combo));
    Shortcut {
        id: Some(ident.id.to_string()),
        group: tag.group.to_string(),
        description: tag.description.unwrap_or_default().to_string(),
        demo: tag.demo.to_string(),
        keys: Vec::new(),
        defaults,
        state: ident.state,
        family: ident.family.map(str::to_string),
        pointer,
        kept: ident.kept,
    }
}

fn described(bind: &Value, combo: &KeyCombo, tag_of: &HashMap<&str, &Tag>) -> Option<Shortcut> {
    if !bind.get("has_description").is_some_and(py::truthy) {
        return None;
    }
    let description = bind.get("description").and_then(Value::as_str)?;
    let tag = tag_of.get(combo.config.as_str());
    Some(Shortcut {
        id: None,
        group: tag.map_or(UNGROUPED, |t| t.group).to_string(),
        description: description.to_string(),
        demo: tag.map_or("", |t| t.demo).to_string(),
        keys: vec![combo.config.clone()],
        defaults: vec![combo.config.clone()],
        state: State::Default,
        family: None,
        pointer: on_pointer(&combo.config),
        kept: false,
    })
}

fn gesture_shortcut(tag: &Tag) -> Option<Shortcut> {
    Gesture::of(tag.keys)?;
    Some(Shortcut {
        id: None,
        group: tag.group.to_string(),
        description: tag.description?.to_string(),
        demo: tag.demo.to_string(),
        keys: vec![tag.keys.to_string()],
        defaults: vec![tag.keys.to_string()],
        state: State::Default,
        family: None,
        pointer: true,
        kept: false,
    })
}

fn name_of(bind: &Value) -> String {
    let text = |field: &str| bind.get(field).and_then(Value::as_str).unwrap_or_default();
    let described = bind.get("has_description").is_some_and(py::truthy);
    match text("description") {
        description if described && !description.is_empty() => description.to_string(),
        _ => text("dispatcher").to_string(),
    }
}

fn on_pointer(config: &str) -> bool {
    Combo::parsed(config).is_some_and(|combo| {
        POINTER_KEYS
            .iter()
            .any(|pointer| combo.key.starts_with(pointer))
    })
}

#[must_use]
pub(super) fn groups(registry: &Registry, mine: &Mine) -> Vec<Group> {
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

fn member_range(combos: &[String]) -> Option<String> {
    let chords = folded_chords(chords_of(combos));
    chords.first().map(|chord| keys_cap(&chord.keys))
}

fn chords_of(combos: &[String]) -> Vec<Chord> {
    combos.iter().filter_map(|combo| chord_of(combo)).collect()
}

fn chord_of(combo: &str) -> Option<Chord> {
    if let Some(gesture) = Gesture::of(combo) {
        return Some(Chord {
            modifiers: gesture.held,
            keys: vec![gesture.motion],
        });
    }
    let combo = KeyCombo::from_config(combo)?;
    Some(Chord {
        modifiers: combo.modifiers,
        keys: vec![combo.key],
    })
}

fn folded_chords(chords: Vec<Chord>) -> Vec<Chord> {
    let mut folded: Vec<Chord> = Vec::new();
    for chord in chords {
        match folded.iter_mut().find(|f| f.modifiers == chord.modifiers) {
            Some(same) => {
                for key in chord.keys {
                    if !same.keys.contains(&key) {
                        same.keys.push(key);
                    }
                }
            }
            None => folded.push(chord),
        }
    }
    folded
}

fn caps_of(chords: Vec<Chord>) -> Vec<Vec<String>> {
    let mut caps: Vec<Vec<String>> = Vec::new();
    for chord in chords {
        let mut combo = chord.modifiers;
        combo.push(keys_cap(&chord.keys));
        if !caps.contains(&combo) {
            caps.push(combo);
        }
    }
    caps
}

fn listed_of(shortcut: &Shortcut) -> Option<Listed> {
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

fn family_stem(description: &str) -> Option<&str> {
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

fn folded(listed: Vec<Listed>) -> Vec<Listed> {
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

fn keys_cap(keys: &[String]) -> String {
    match keys {
        [first, .., last] if keys.len() > SPELLED_OUT_KEYS_MAX => {
            format!("{first}{KEY_RANGE}{last}")
        }
        _ => keys.join(" "),
    }
}

#[cfg(test)]
mod tests;
