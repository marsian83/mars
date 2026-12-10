use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;
use tokio::sync::OnceCell;
use zbus::Connection;
use zbus::names::WellKnownName;
use zbus::zvariant::Value;

use super::app_scope;
use super::bus_call;
use super::bus_call::{CallError, Target};
use super::desktop;
use super::desktop::Entry;
use super::exec_line;
use super::name_owner;

const APPLICATION: &str = "org.freedesktop.Application";
const SERVICES_FOLDER: &str = "dbus-1/services";
const SERVICE_FILE_SUFFIX: &str = ".service";
const ACTIVATION_TOKEN: &str = "activation-token";
const STARTUP_ID: &str = "desktop-startup-id";
const ANSWER_WITHIN: Duration = Duration::from_secs(15);
const NOT_ON_THE_BUS: [&str; 4] = [
    "org.freedesktop.DBus.Error.ServiceUnknown",
    "org.freedesktop.DBus.Error.NameHasNoOwner",
    "org.freedesktop.DBus.Error.UnknownMethod",
    "org.freedesktop.DBus.Error.UnknownObject",
];

static SESSION: OnceCell<Connection> = OnceCell::const_new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivatableApp {
    bus_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    Action {
        name: String,
        parameter: Option<String>,
    },
    Open(Vec<String>),
    Plain,
}

#[derive(Debug, Error)]
pub enum ActivationError {
    #[error("{0}")]
    NotOnTheBus(CallError),
    #[error("{0}")]
    Failed(CallError),
}

impl Activation {
    #[must_use]
    pub fn of(
        action: Option<&str>,
        parameter: Option<&str>,
        files: &[String],
    ) -> Option<Activation> {
        match (action, files) {
            (Some(_), [_, ..]) => None,
            (Some(action), []) => Some(Activation::Action {
                name: action.to_string(),
                parameter: parameter.map(String::from),
            }),
            (None, [_, ..]) => Some(Activation::Open(
                files.iter().map(|file| exec_line::uri_of(file)).collect(),
            )),
            (None, []) => Some(Activation::Plain),
        }
    }

    #[must_use]
    pub fn method(&self) -> &'static str {
        match self {
            Activation::Action { .. } => "ActivateAction",
            Activation::Open(_) => "Open",
            Activation::Plain => "Activate",
        }
    }
}

impl fmt::Display for Activation {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Activation::Action { name, .. } => write!(out, "{} {name}", self.method()),
            Activation::Open(uris) => write!(out, "{} {}", self.method(), uris.join(" ")),
            Activation::Plain => write!(out, "{}", self.method()),
        }
    }
}

impl ActivatableApp {
    #[must_use]
    pub fn of(entry: &Entry) -> Option<ActivatableApp> {
        if !entry.dbus_activatable {
            return None;
        }
        let bus_name = app_scope::app_of_entry(&entry.id);
        WellKnownName::try_from(bus_name).ok()?;
        Some(ActivatableApp {
            bus_name: bus_name.to_string(),
        })
    }

    #[must_use]
    pub fn object_path(&self) -> String {
        let path: String = self
            .bus_name
            .chars()
            .map(|character| match character {
                '.' => '/',
                '-' => '_',
                other => other,
            })
            .collect();
        format!("/{path}")
    }

    #[must_use]
    pub fn has_service_file_in(&self, service_folders: &[PathBuf]) -> bool {
        let file = format!("{}{SERVICE_FILE_SUFFIX}", self.bus_name);
        service_folders
            .iter()
            .any(|folder| folder.join(&file).is_file())
    }

    pub async fn is_reachable(&self, session: &Connection) -> bool {
        let app = self.clone();
        let has_service_file = tokio::task::spawn_blocking(move || {
            app.has_service_file_in(&session_service_folders())
        })
        .await
        .is_ok_and(|found| found);
        has_service_file || name_owner::current(session, &self.bus_name).await.is_some()
    }

    pub async fn activate(
        &self,
        session: &Connection,
        activation: &Activation,
        token: Option<&str>,
    ) -> Result<(), ActivationError> {
        let path = self.object_path();
        let target = Target {
            service: &self.bus_name,
            path: &path,
            interface: APPLICATION,
        };
        let platform_data = platform_data(token);
        let method = activation.method();
        let answered = match activation {
            Activation::Action { name, parameter } => {
                let parameter: Vec<Value<'_>> = parameter
                    .iter()
                    .map(|text| Value::from(text.as_str()))
                    .collect();
                let body = (name.as_str(), parameter, platform_data);
                bus_call::call_starting_service(session, &target, method, &body, ANSWER_WITHIN)
                    .await
            }
            Activation::Open(uris) => {
                let body = (uris, platform_data);
                bus_call::call_starting_service(session, &target, method, &body, ANSWER_WITHIN)
                    .await
            }
            Activation::Plain => {
                let body = (platform_data,);
                bus_call::call_starting_service(session, &target, method, &body, ANSWER_WITHIN)
                    .await
            }
        };
        answered.map_err(|error| {
            if not_on_the_bus(&error) {
                ActivationError::NotOnTheBus(error)
            } else {
                ActivationError::Failed(error)
            }
        })
    }
}

fn platform_data(token: Option<&str>) -> HashMap<&'static str, Value<'_>> {
    token
        .into_iter()
        .flat_map(|token| [ACTIVATION_TOKEN, STARTUP_ID].map(|key| (key, Value::from(token))))
        .collect()
}

fn session_service_folders() -> Vec<PathBuf> {
    desktop::data_dirs()
        .into_iter()
        .map(|dir| dir.join(SERVICES_FOLDER))
        .collect()
}

#[must_use]
pub fn not_on_the_bus(error: &CallError) -> bool {
    matches!(error, CallError::Remote { name, .. } if NOT_ON_THE_BUS.contains(&name.as_str()))
}

pub async fn session() -> zbus::Result<&'static Connection> {
    SESSION.get_or_try_init(Connection::session).await
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::process;

    use super::*;

    fn entry(id: &str, dbus_activatable: bool) -> Entry {
        Entry {
            id: id.into(),
            dbus_activatable,
            ..Entry::default()
        }
    }

    fn app(bus_name: &str) -> ActivatableApp {
        ActivatableApp::of(&entry(&format!("{bus_name}.desktop"), true)).unwrap()
    }

    #[test]
    fn the_object_path_is_the_bus_name_with_dots_as_slashes_and_dashes_as_underscores() {
        assert_eq!(
            app("com.mitchellh.ghostty").object_path(),
            "/com/mitchellh/ghostty"
        );
        assert_eq!(
            app("org.example.My-App2").object_path(),
            "/org/example/My_App2"
        );
    }

    #[test]
    fn only_a_flagged_entry_whose_id_is_a_bus_name_activates_on_the_bus() {
        assert_eq!(
            ActivatableApp::of(&entry("com.mitchellh.ghostty.desktop", true)),
            Some(ActivatableApp {
                bus_name: "com.mitchellh.ghostty".into()
            })
        );
        assert_eq!(
            ActivatableApp::of(&entry("com.mitchellh.ghostty.desktop", false)),
            None
        );
        for not_a_bus_name in ["zen.desktop", "org..double.desktop", "9lives.app.desktop"] {
            assert_eq!(
                ActivatableApp::of(&entry(not_a_bus_name, true)),
                None,
                "{not_a_bus_name}"
            );
        }
    }

    #[test]
    fn a_service_file_counts_only_under_the_bus_name_in_a_services_folder() {
        let folder = env::temp_dir().join(format!("mars-core-services-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("org.example.Term.service"), "[D-BUS Service]\n").unwrap();
        let folders = [PathBuf::from("/nonexistent"), folder.clone()];
        assert!(app("org.example.Term").has_service_file_in(&folders));
        assert!(!app("org.example.Other").has_service_file_in(&folders));
        assert!(!app("org.example.Term").has_service_file_in(&folders[..1]));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_action_activates_it_files_open_and_neither_activates_the_app() {
        let files = ["/t/a b.txt".to_string(), "https://example.org/".to_string()];
        let action = Activation::of(Some("new-window"), None, &[]).unwrap();
        assert_eq!(
            action,
            Activation::Action {
                name: "new-window".into(),
                parameter: None
            }
        );
        assert_eq!(action.method(), "ActivateAction");
        let with_parameter = Activation::of(Some("open-expression"), Some("2+2"), &[]).unwrap();
        assert_eq!(
            with_parameter,
            Activation::Action {
                name: "open-expression".into(),
                parameter: Some("2+2".into())
            }
        );
        let open = Activation::of(None, None, &files).unwrap();
        assert_eq!(
            open,
            Activation::Open(vec![
                "file:///t/a%20b.txt".into(),
                "https://example.org/".into()
            ])
        );
        assert_eq!(open.method(), "Open");
        let plain = Activation::of(None, None, &[]).unwrap();
        assert_eq!(plain.method(), "Activate");
        assert_eq!(Activation::of(Some("new-window"), None, &files), None);
    }

    #[test]
    fn the_activation_token_goes_in_both_platform_data_keys() {
        let data = platform_data(Some("tok"));
        assert_eq!(data.len(), 2);
        assert_eq!(data[ACTIVATION_TOKEN], Value::from("tok"));
        assert_eq!(data[STARTUP_ID], Value::from("tok"));
        assert!(platform_data(None).is_empty());
    }
}
