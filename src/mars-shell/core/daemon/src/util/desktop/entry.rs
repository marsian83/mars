use std::path::PathBuf;

use thiserror::Error;

use super::app_index::{BINARY_PACKAGE_SUFFIX, identity_key, last_dotted_part, program_name};
use crate::util::exec_line::{self, EntryFields, ExecError};
use crate::util::shell_words::shell_argv;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub generic_name: String,
    pub keywords: Vec<String>,
    pub executable: String,
    pub exec: String,
    pub icon: Option<String>,
    pub wm_class: Option<String>,
    pub terminal: bool,
    pub dbus_activatable: bool,
    pub no_display: bool,
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
    pub actions: Vec<Action>,
    pub mime_types: Vec<String>,
    pub categories: Vec<String>,
    pub data_dir: PathBuf,
    pub file: PathBuf,
    pub working_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub exec: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StartError {
    #[error("{entry} has no action {action}")]
    NoAction { entry: String, action: String },
    #[error("{entry}: {reason}")]
    Exec { entry: String, reason: ExecError },
}

impl Entry {
    #[must_use]
    pub fn should_show(&self, desktops: &[String]) -> bool {
        if self.no_display {
            return false;
        }
        if !self.only_show_in.is_empty() {
            return desktops
                .iter()
                .any(|desktop| self.only_show_in.contains(desktop));
        }
        !desktops
            .iter()
            .any(|desktop| self.not_show_in.contains(desktop))
    }

    pub fn command_lines(
        &self,
        action: Option<&str>,
        files: &[String],
    ) -> Result<Vec<Vec<String>>, StartError> {
        let exec = match action {
            None => &self.exec,
            Some(action) => {
                &self
                    .actions
                    .iter()
                    .find(|listed| listed.id == action)
                    .ok_or_else(|| StartError::NoAction {
                        entry: self.id.clone(),
                        action: action.to_string(),
                    })?
                    .exec
            }
        };
        let fields = EntryFields {
            name: &self.name,
            icon: self.icon.as_deref(),
            file: &self.file,
        };
        exec_line::command_lines(exec, fields, files).map_err(|reason| StartError::Exec {
            entry: self.id.clone(),
            reason,
        })
    }

    #[must_use]
    pub(super) fn is_started_by(&self, command: &[String]) -> bool {
        shell_argv(&self.exec).is_some_and(|own| {
            own.iter()
                .skip(1)
                .filter(|word| !word.starts_with(['-', '%', '@']))
                .all(|word| command.contains(word))
        })
    }

    #[must_use]
    pub fn description(&self) -> String {
        if self.generic_name.is_empty() || self.generic_name == self.name {
            return self.name.clone();
        }
        format!("{} - {}", self.name, self.generic_name)
    }

    #[must_use]
    pub fn window_classes(&self) -> Vec<String> {
        let id = identity_key(&self.id);
        let program = program_name(&self.executable);
        let without_bin = program
            .strip_suffix(BINARY_PACKAGE_SUFFIX)
            .unwrap_or(&program)
            .to_string();
        let mut classes: Vec<String> = Vec::new();
        let named = self.wm_class.iter().map(|class| class.to_lowercase());
        let guesses = [
            id.clone(),
            last_dotted_part(&id).to_string(),
            program,
            without_bin,
        ];
        for class in named.chain(guesses) {
            if !class.is_empty() && !classes.contains(&class) {
                classes.push(class);
            }
        }
        classes
    }
}
