use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Restart {
    None,
    ToUse,
    ToFinish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Use,
    Install,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    PartOfMars,
    PartOfMarsAgain,
    Recommended,
    Offered,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PackageChange {
    Install(Vec<String>),
    Remove(Vec<String>),
}

#[derive(Clone, Debug)]
pub(super) struct Choice {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) in_use: bool,
    pub(super) installed: bool,
    pub(super) source: Source,
    pub(super) restart: Restart,
    pub(super) action: Option<Action>,
    pub(super) unavailable: Option<&'static str>,
    pub(super) title: String,
    pub(super) change: Option<PackageChange>,
}

impl Restart {
    #[must_use]
    pub(super) fn of_module(newest_install: Option<i64>, booted_at: i64, loaded: bool) -> Restart {
        match (newest_install, loaded) {
            (Some(installed_at), false) if installed_at > booted_at => Restart::ToUse,
            (None, true) => Restart::ToFinish,
            _ => Restart::None,
        }
    }

    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Restart::None => "none",
            Restart::ToUse => "to_use",
            Restart::ToFinish => "to_finish",
        }
    }
}

impl Action {
    fn as_str(self) -> &'static str {
        match self {
            Action::Use => "use",
            Action::Install => "install",
            Action::Remove => "remove",
        }
    }
}

impl PackageChange {
    #[must_use]
    pub(super) fn plan_request(&self, title: &str) -> Value {
        match self {
            PackageChange::Install(names) => {
                json!({"kind": "packages", "title": title, "install": names})
            }
            PackageChange::Remove(names) => {
                json!({"kind": "packages", "title": title, "remove": names})
            }
        }
    }
}

impl Choice {
    #[must_use]
    pub(super) fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "in_use": self.in_use,
            "installed": self.installed,
            "recommended": self.recommended(),
            "restart": self.restart.as_str(),
            "action": self.action.map(Action::as_str),
            "unavailable": self.unavailable,
        })
    }

    #[must_use]
    pub(super) fn waits_to_be_chosen(&self) -> bool {
        self.recommended() && !self.installed && self.unavailable.is_none()
    }

    #[must_use]
    pub(super) fn is_an_installed_driver(&self) -> bool {
        self.installed && self.action == Some(Action::Remove)
    }

    fn recommended(&self) -> bool {
        matches!(self.source, Source::Recommended | Source::PartOfMarsAgain)
    }
}
