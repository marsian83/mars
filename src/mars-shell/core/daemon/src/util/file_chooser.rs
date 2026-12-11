use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::hub::Hub;
use crate::mailbox::{CANCELED, CmdError};
use crate::util::wire_path;

pub const PICK: &str = "files.pick";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickMode {
    #[default]
    Open,
    Save,
    Folder,
    SaveMany,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    Glob(String),
    Mime(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    pub patterns: Vec<Pattern>,
}

impl Filter {
    #[must_use]
    pub fn of_globs(name: &str, globs: &[&str]) -> Filter {
        let patterns = globs.iter().map(|glob| Pattern::Glob(glob.to_string()));
        Filter {
            name: name.to_string(),
            patterns: patterns.collect(),
        }
    }

    #[must_use]
    pub fn of_mime_types(name: &str, types: &[&str]) -> Filter {
        let patterns = types.iter().map(|mime| Pattern::Mime(mime.to_string()));
        Filter {
            name: name.to_string(),
            patterns: patterns.collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AskingApp {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl AskingApp {
    #[must_use]
    pub fn settings() -> AskingApp {
        AskingApp::of_id("com.marslinux.settings")
    }

    #[must_use]
    pub fn inbox() -> AskingApp {
        AskingApp::of_the_shell("Inbox", "com.marslinux.inbox")
    }

    #[must_use]
    pub fn of_the_shell(name: &str, icon: &str) -> AskingApp {
        AskingApp {
            id: None,
            name: name.to_string(),
            icon: Some(icon.to_string()),
        }
    }

    #[must_use]
    pub fn of_id(id: &str) -> AskingApp {
        AskingApp {
            id: (!id.is_empty()).then(|| id.to_string()),
            ..AskingApp::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice(
    pub String,
    pub String,
    pub Vec<(String, String)>,
    pub String,
);

const MOST_CHOICES: usize = 16;
const MOST_OPTIONS: usize = 64;
const MOST_LABEL_CHARS: usize = 200;
const CHECKED: &str = "true";
const UNCHECKED: &str = "false";

fn clipped(text: String) -> String {
    match text.char_indices().nth(MOST_LABEL_CHARS) {
        Some((end, _)) => text[..end].to_string(),
        None => text,
    }
}

fn first_of_each_id(entries: Vec<(String, String)>, most: usize) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    entries
        .into_iter()
        .filter(|(id, _)| !id.is_empty() && seen.insert(id.clone()))
        .take(most)
        .map(|(id, label)| (id, clipped(label)))
        .collect()
}

impl Choice {
    #[must_use]
    pub fn offered(choices: Vec<Choice>) -> Vec<Choice> {
        let named = choices.into_iter().map(|choice| (choice.0.clone(), choice));
        let mut seen = std::collections::HashSet::new();
        named
            .filter(|(id, _)| !id.is_empty() && seen.insert(id.clone()))
            .take(MOST_CHOICES)
            .map(|(_, choice)| {
                Choice(
                    choice.0,
                    clipped(choice.1),
                    first_of_each_id(choice.2, MOST_OPTIONS),
                    choice.3,
                )
            })
            .collect()
    }

    fn is_a_check(&self) -> bool {
        self.2.is_empty()
    }

    fn takes(&self, value: &str) -> bool {
        if self.is_a_check() {
            return value == CHECKED || value == UNCHECKED;
        }
        self.2.iter().any(|(id, _)| id == value)
    }

    fn initial(&self) -> String {
        if self.takes(&self.3) {
            return self.3.clone();
        }
        match self.2.first() {
            Some((first, _)) => first.clone(),
            None => UNCHECKED.to_string(),
        }
    }

    #[must_use]
    pub fn answered(&self, picked: &[(String, String)]) -> (String, String) {
        let value = picked
            .iter()
            .find(|(id, value)| *id == self.0 && self.takes(value))
            .map_or_else(|| self.initial(), |(_, value)| value.clone());
        (self.0.clone(), value)
    }

    #[must_use]
    pub fn shown(&self) -> Value {
        let options = self
            .2
            .iter()
            .map(|(id, label)| json!({"id": id, "label": label}));
        json!({
            "id": self.0,
            "label": self.1,
            "options": options.collect::<Vec<Value>>(),
            "value": self.initial(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickArgs {
    pub mode: PickMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
    #[serde(default)]
    pub app: AskingApp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accept: Option<String>,
    #[serde(default)]
    pub multiple: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<usize>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "wire_path::maybe"
    )]
    pub folder: Option<PathBuf>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "wire_path::maybe"
    )]
    pub file: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickAnswer {
    #[serde(with = "wire_path::many")]
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    pub filter: Option<usize>,
    #[serde(default)]
    pub choices: Vec<(String, String)>,
}

pub struct Ask<'a> {
    pub app: AskingApp,
    pub key: &'a str,
    pub title: &'a str,
    pub filter: Option<Filter>,
    pub multiple: bool,
    pub folder: Option<&'a Path>,
}

impl Ask<'_> {
    fn pick(&self) -> PickArgs {
        PickArgs {
            app: self.app.clone(),
            key: Some(self.key.to_string()),
            title: Some(self.title.to_string()),
            multiple: self.multiple,
            filter: self.filter.is_some().then_some(0),
            filters: self.filter.iter().cloned().collect(),
            folder: self.folder.map(Path::to_path_buf),
            ..PickArgs::default()
        }
    }
}

pub async fn picked(hub: &Hub, args: &PickArgs) -> Result<PickAnswer, CmdError> {
    let args = serde_json::to_value(args)
        .map_err(|error| CmdError::bad_request(format!("{PICK}: {error}")))?;
    let answer = hub
        .ask(PICK, args)
        .await
        .map_err(|_| CmdError::unavailable("the file picker went away".into()))??;
    serde_json::from_value(answer)
        .map_err(|error| CmdError::new("internal", format!("{PICK} answered: {error}")))
}

pub async fn files_chosen(hub: &Hub, ask: &Ask<'_>) -> Result<Vec<PathBuf>, CmdError> {
    match picked(hub, &ask.pick()).await {
        Ok(answer) => Ok(answer.paths),
        Err(error) if error.code == CANCELED => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}
