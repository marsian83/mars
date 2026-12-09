use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use thiserror::Error;
use toml_edit::DocumentMut;
use toml_edit::Table;

const FILE: &str = "features.toml";
const FEATURES: &str = "feature";
const INSTANCES: &str = "instances";
const TEMPLATE_INSTANCE: &str = "@*.";
const QUOTES: [char; 2] = ['\'', '"'];
const COMMAND_SEPARATOR: char = ';';
const NEXT_WORD_IS_A_COMMAND: [&str; 5] = ["-c", "exec", "&&", "||", "|"];

#[derive(Debug, Error)]
pub(super) enum CatalogError {
    #[error("{}: {source}", path.display())]
    Unreadable { path: PathBuf, source: io::Error },
    #[error("{} isn't TOML: {source}", path.display())]
    Broken {
        path: PathBuf,
        source: toml_edit::TomlError,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Feature {
    pub id: String,
    pub name: String,
    pub glyph: String,
    pub page: Option<String>,
    pub slice: Option<String>,
    pub units: Vec<String>,
    pub system_units: Vec<String>,
    pub start: Vec<String>,
    pub core_modules: Vec<String>,
    pub requires: Vec<String>,
    pub switch: bool,
    pub instances: bool,
}

impl Feature {
    #[must_use]
    pub(super) fn owns_unit(&self, unit: &str) -> bool {
        self.units.iter().any(|pattern| unit_matches(pattern, unit))
    }

    #[must_use]
    pub(super) fn starts_program(&self, program: &str) -> bool {
        self.start
            .iter()
            .any(|command| programs_in(command).contains(&program))
    }

    #[must_use]
    pub(super) fn instance_template(&self) -> Option<&str> {
        self.instances
            .then(|| {
                self.units
                    .iter()
                    .find(|unit| unit.contains(TEMPLATE_INSTANCE))
            })
            .flatten()
            .map(String::as_str)
    }
}

fn programs_in(command: &str) -> Vec<&str> {
    let mut programs = Vec::new();
    let mut at_command = true;
    for word in command.split_whitespace() {
        let word = word.trim_matches(QUOTES);
        let bare = word.trim_end_matches(COMMAND_SEPARATOR);
        if at_command && !bare.is_empty() {
            programs.push(bare.rsplit('/').next().unwrap_or(bare));
        }
        at_command = word.ends_with(COMMAND_SEPARATOR) || NEXT_WORD_IS_A_COMMAND.contains(&bare);
    }
    programs
}

#[must_use]
pub(super) fn unit_matches(pattern: &str, unit: &str) -> bool {
    match pattern.split_once(TEMPLATE_INSTANCE) {
        Some((template, suffix)) => unit
            .strip_prefix(template)
            .and_then(|rest| rest.strip_prefix('@'))
            .and_then(|rest| rest.strip_suffix(suffix))
            .and_then(|instance| instance.strip_suffix('.'))
            .is_some_and(|instance| !instance.is_empty()),
        None => pattern == unit,
    }
}

#[must_use]
pub(super) fn instance_of<'unit>(pattern: &str, unit: &'unit str) -> Option<&'unit str> {
    let (template, suffix) = pattern.split_once(TEMPLATE_INSTANCE)?;
    unit.strip_prefix(template)?
        .strip_prefix('@')?
        .strip_suffix(suffix)?
        .strip_suffix('.')
        .filter(|instance| !instance.is_empty())
}

#[must_use]
pub(super) fn instance_unit(pattern: &str, instance: &str) -> Option<String> {
    let (template, suffix) = pattern.split_once(TEMPLATE_INSTANCE)?;
    Some(format!("{template}@{instance}.{suffix}"))
}

#[must_use]
pub(super) fn catalog_path() -> PathBuf {
    mars_prefix::share().join(FILE)
}

pub(super) fn read_catalog(path: &Path) -> Result<Vec<Feature>, CatalogError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(CatalogError::Unreadable {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    features_in(&text).map_err(|source| CatalogError::Broken {
        path: path.to_path_buf(),
        source,
    })
}

fn features_in(text: &str) -> Result<Vec<Feature>, toml_edit::TomlError> {
    let document: DocumentMut = text.parse()?;
    let Some(features) = document
        .get(FEATURES)
        .and_then(toml_edit::Item::as_array_of_tables)
    else {
        return Ok(Vec::new());
    };
    Ok(features.iter().filter_map(feature_of).collect())
}

fn feature_of(table: &Table) -> Option<Feature> {
    let text = |key: &str| {
        table
            .get(key)
            .and_then(|item| item.as_str())
            .map(str::to_string)
    };
    let texts = |key: &str| -> Vec<String> {
        table
            .get(key)
            .and_then(toml_edit::Item::as_array)
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect()
    };
    let id = text("id").filter(|id| !id.is_empty())?;
    Some(Feature {
        name: text("name").unwrap_or_else(|| id.clone()),
        glyph: text("glyph").unwrap_or_default(),
        page: text("page"),
        slice: text("slice"),
        units: texts("units"),
        system_units: texts("system_units"),
        start: texts("start"),
        core_modules: texts("core_modules"),
        requires: texts("requires"),
        switch: table.get("switch").and_then(toml_edit::Item::as_bool) != Some(false),
        instances: text("children").as_deref() == Some(INSTANCES),
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = r#"
[[feature]]
id = "dictation"
name = "Dictation"
glyph = "mic"
page = "dictation"
slice = "app-mars\\x2ddictation.slice"
weight = 1000
units = ["mars-dictate.service"]
requires = ["microphone"]

[[feature]]
id = "inbox"
name = "Inbox"
slice = "app-mars\\x2dinbox.slice"
units = ["mars-inbox@*.service"]
children = "instances"

[[feature]]
id = "focus"
name = "Focus boost"
core_modules = ["focus"]

[[feature]]
id = "laptop"
name = "Laptop support"
switch = false
start = ["mars-clamshell watch", "mars-caret"]
"#;

    fn catalog() -> Vec<Feature> {
        features_in(CATALOG).unwrap()
    }

    #[test]
    fn features_come_in_file_order_with_their_defaults() {
        let features = catalog();
        let ids: Vec<&str> = features.iter().map(|feature| feature.id.as_str()).collect();
        assert_eq!(ids, ["dictation", "inbox", "focus", "laptop"]);
        assert_eq!(
            features[0].slice.as_deref(),
            Some("app-mars\\x2ddictation.slice")
        );
        assert_eq!(features[0].requires, ["microphone"]);
        assert!(features[0].switch && !features[0].instances);
        assert!(!features[3].switch);
        assert_eq!(features[2].slice, None);
        assert_eq!(features[2].core_modules, ["focus"]);
    }

    #[test]
    fn a_template_owns_its_instances_only() {
        let inbox = &catalog()[1];
        assert_eq!(inbox.instance_template(), Some("mars-inbox@*.service"));
        assert!(inbox.owns_unit("mars-inbox@slack.service"));
        assert!(!inbox.owns_unit("mars-inbox@.service"));
        assert!(!inbox.owns_unit("mars-inbox-helper.service"));
        assert_eq!(
            instance_of("mars-inbox@*.service", "mars-inbox@gmail.service"),
            Some("gmail")
        );
        assert_eq!(
            instance_unit("mars-inbox@*.service", "slack").as_deref(),
            Some("mars-inbox@slack.service")
        );
    }

    #[test]
    fn start_commands_name_every_program_they_run() {
        let clipboard = Feature {
            start: vec!["sh -c 'cliphist wipe; exec wl-paste --watch cliphist store'".into()],
            ..Feature::default()
        };
        assert_eq!(
            programs_in(&clipboard.start[0]),
            ["sh", "cliphist", "exec", "wl-paste"]
        );
        assert!(clipboard.starts_program("wl-paste"));
        assert!(!clipboard.starts_program("store"));
        let laptop = &catalog()[3];
        assert!(laptop.starts_program("mars-caret"));
        assert!(!laptop.starts_program("watch"));
    }

    #[test]
    fn a_missing_catalog_is_empty() {
        assert!(
            read_catalog(Path::new("/nonexistent/features.toml"))
                .unwrap()
                .is_empty()
        );
    }
}
