use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;
use tokio::fs;

use crate::modules::hypr::gesture::Gesture;
use crate::modules::hypr::key_combo::{Combo, KeyCombo};
use crate::modules::hypr::socket::{self, LuaVerb};
use crate::util::py;

const UNGROUPED: &str = "Other";

const DONE: &str = "ok";
const FIELD_SEPARATOR: char = '\t';
const DEFAULTS_SEPARATOR: char = ' ';
pub(super) const KEPT: &str = "kept";
const POINTER_KEYS: [&str; 2] = ["mouse", "gesture:"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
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
pub(crate) struct Shortcut {
    pub(crate) id: Option<String>,
    pub(crate) group: String,
    pub(crate) description: String,
    pub(crate) demo: String,
    pub(crate) keys: Vec<String>,
    pub(crate) defaults: Vec<String>,
    pub(crate) state: State,
    pub(crate) family: Option<String>,
    pub(crate) pointer: bool,
    pub(crate) kept: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Registry {
    pub(crate) shortcuts: Vec<Shortcut>,
    pub(crate) others: Vec<(String, String)>,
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

pub(crate) async fn registry() -> io::Result<Registry> {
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

pub(super) fn registry_of(binds: &Value, groups: &str) -> Registry {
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
