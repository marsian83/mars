use serde_json::Value;

use super::desk::Workspace;

pub(super) const OPTION: &str = "getoption plugin:mars_float:workspaces";
const OPTION_TEXT: &str = "str";
const EVERY_WORKSPACE: &str = "*";
const NAMES_APART: char = ',';

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct FloatingWorkspaces {
    every: bool,
    names: Vec<String>,
}

impl FloatingWorkspaces {
    #[must_use]
    pub(super) fn of_answer(answer: Option<&Value>) -> FloatingWorkspaces {
        answer
            .and_then(|answer| answer.get(OPTION_TEXT))
            .and_then(Value::as_str)
            .map(FloatingWorkspaces::from)
            .unwrap_or_default()
    }

    #[must_use]
    pub(super) fn floats(&self, workspace: &Workspace) -> bool {
        self.every || self.names.contains(&workspace.name)
    }
}

impl From<&str> for FloatingWorkspaces {
    fn from(option: &str) -> FloatingWorkspaces {
        let mut chosen = FloatingWorkspaces::default();
        for name in option.split(NAMES_APART).map(str::trim) {
            if name == EVERY_WORKSPACE {
                chosen.every = true;
            } else if !name.is_empty() {
                chosen.names.push(name.to_string());
            }
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn workspace(name: &str) -> Workspace {
        Workspace {
            id: 3,
            name: name.into(),
        }
    }

    #[test]
    fn an_empty_option_floats_nothing_and_a_star_floats_every_workspace() {
        assert!(!FloatingWorkspaces::from("").floats(&workspace("3")));
        assert!(!FloatingWorkspaces::from(" , ").floats(&workspace("3")));
        assert!(FloatingWorkspaces::from("*").floats(&workspace("3")));
        assert!(FloatingWorkspaces::from("1, *").floats(&workspace("web")));
    }

    #[test]
    fn a_list_floats_only_the_workspaces_it_names() {
        let chosen = FloatingWorkspaces::from("1, 3 ,web");
        assert!(chosen.floats(&workspace("3")));
        assert!(chosen.floats(&workspace("web")));
        assert!(!chosen.floats(&workspace("2")));
        assert!(!chosen.floats(&workspace("we")));
    }

    #[test]
    fn hyprland_without_the_plugin_floats_nothing() {
        assert_eq!(
            FloatingWorkspaces::of_answer(None),
            FloatingWorkspaces::default()
        );
        assert!(
            FloatingWorkspaces::of_answer(Some(&json!({"option": "x", "str": "*"})))
                .floats(&workspace("1"))
        );
    }
}
