use std::collections::HashMap;

use serde_json::Value;

use super::note::Hint;
use crate::util::desktop::{self, Entry};

const OWN_HINT: &str = "x-mars-own";
const APP_KEY_HINT: &str = "x-mars-app-key";
const DESKTOP_ENTRY_HINT: &str = "desktop-entry";
const NAMED_ONLY: &str = "name:";
const NOBODY: &str = "other";
const NOBODY_LISTED_AS: &str = "Other";
pub(super) const LONGEST: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub key: String,
    pub name: String,
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub summary: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Mars {
        shows_in_quiet: bool,
        said_to_others: Option<Said>,
    },
    App(Sender),
}

impl Said {
    #[must_use]
    pub(super) fn asked(value: &Value) -> Option<Said> {
        let text = |name: &str| value[name].as_str().unwrap_or_default().to_string();
        value["summary"].is_string().then(|| Said {
            summary: text("summary"),
            body: text("body"),
        })
    }
}

impl Sender {
    #[must_use]
    pub(super) fn known_by(key: &str) -> Sender {
        let apps = desktop::installed_apps();
        if let Some(installed) = apps.entry_for(key).filter(|entry| entry.id == key) {
            return Sender {
                key: key.into(),
                name: shortened(&installed.display_name),
                icon: installed.icon.clone().unwrap_or_default(),
            };
        }
        let named = key.strip_prefix(NAMED_ONLY).unwrap_or(key);
        let last = named.rsplit('/').next().unwrap_or(named);
        let mut letters = last.chars();
        let first = letters.next().map(char::to_uppercase);
        Sender {
            key: key.into(),
            name: first.into_iter().flatten().chain(letters).collect(),
            icon: String::new(),
        }
    }
}

pub(super) struct Named<'call> {
    pub(super) app_name: &'call str,
    pub(super) installed: Option<&'call Entry>,
    pub(super) inner_app: Option<&'call str>,
    pub(super) icon: &'call str,
}

impl Origin {
    #[must_use]
    pub(super) fn of_call(
        hints: &HashMap<String, Hint>,
        named: &Named<'_>,
        critical: bool,
    ) -> Origin {
        let entry = text(hints, DESKTOP_ENTRY_HINT).unwrap_or_default();
        if entry.is_empty() && matches!(hints.get(OWN_HINT), Some(Hint::Bool(true))) {
            return Origin::mars(critical);
        }
        let name = match (named.inner_app, named.installed) {
            (Some(inner), _) => inner,
            (None, Some(installed)) => &installed.display_name,
            (None, None) if !named.app_name.is_empty() => named.app_name,
            (None, None) if !entry.is_empty() => entry,
            (None, None) => NOBODY_LISTED_AS,
        };
        let key = match text(hints, APP_KEY_HINT) {
            Some(key) => key.to_string(),
            None => key_of(named, entry),
        };
        let icon = match (named.inner_app, named.installed) {
            (None, Some(installed)) => installed.icon.as_deref().unwrap_or(named.icon),
            _ => named.icon,
        };
        Origin::App(Sender {
            key: shortened(&key),
            name: shortened(name),
            icon: icon.to_string(),
        })
    }

    #[must_use]
    pub(super) fn mars(shows_in_quiet: bool) -> Origin {
        Origin::Mars {
            shows_in_quiet,
            said_to_others: None,
        }
    }

    #[must_use]
    pub(super) fn named(name: &str, icon: &str) -> Origin {
        let named = Named {
            app_name: name,
            installed: None,
            inner_app: None,
            icon,
        };
        Origin::of_call(&HashMap::new(), &named, false)
    }

    #[must_use]
    pub(super) fn sender(&self) -> Option<&Sender> {
        match self {
            Origin::Mars { .. } => None,
            Origin::App(sender) => Some(sender),
        }
    }

    #[must_use]
    pub(super) fn passes_every_quiet_time(&self) -> bool {
        matches!(
            self,
            Origin::Mars {
                shows_in_quiet: true,
                ..
            }
        )
    }

    #[must_use]
    pub(super) fn key(&self) -> &str {
        self.sender().map_or("", |sender| &sender.key)
    }
}

fn key_of(named: &Named<'_>, entry: &str) -> String {
    let only_name = [named.app_name, entry]
        .into_iter()
        .find(|name| !name.is_empty());
    let bundle = match (named.installed, only_name) {
        (Some(installed), _) => installed.id.clone(),
        (None, Some(name)) => format!("{NAMED_ONLY}{}", name.to_lowercase()),
        (None, None) => NOBODY.to_string(),
    };
    match named.inner_app {
        Some(inner) => format!("{bundle}/{}", inner.to_lowercase()),
        None => bundle,
    }
}

fn text<'hints>(hints: &'hints HashMap<String, Hint>, name: &str) -> Option<&'hints str> {
    match hints.get(name) {
        Some(Hint::Str(text)) if !text.is_empty() => Some(text),
        _ => None,
    }
}

#[must_use]
pub(super) fn shortened(text: &str) -> String {
    text.chars().take(LONGEST).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn telegram() -> Entry {
        Entry {
            id: "org.telegram.desktop".into(),
            display_name: "Telegram".into(),
            icon: Some("telegram".into()),
            ..Entry::default()
        }
    }

    fn named<'call>(app_name: &'call str, installed: Option<&'call Entry>) -> Named<'call> {
        Named {
            app_name,
            installed,
            inner_app: None,
            icon: "",
        }
    }

    fn origin(hints: &[(&str, Hint)], named: &Named<'_>) -> Origin {
        let hints = hints
            .iter()
            .map(|(name, hint)| ((*name).to_string(), hint.clone()))
            .collect();
        Origin::of_call(&hints, named, true)
    }

    fn listed(origin: &Origin) -> (&str, &str) {
        let sender = origin.sender().expect("an app");
        (&sender.key, &sender.name)
    }

    #[test]
    fn an_installed_app_goes_by_its_id_and_a_script_with_its_name_does_not() {
        let telegram = telegram();
        let app = origin(&[], &named("Telegram", Some(&telegram)));
        assert_eq!(listed(&app), ("org.telegram.desktop", "Telegram"));
        let script = origin(&[], &named("Telegram", None));
        assert_eq!(listed(&script), ("name:telegram", "Telegram"));
    }

    #[test]
    fn an_app_within_another_has_a_row_of_its_own() {
        let telegram = telegram();
        let inner = Named {
            inner_app: Some("Bank"),
            ..named("Telegram", Some(&telegram))
        };
        let within = origin(&[], &inner);
        assert_eq!(listed(&within), ("org.telegram.desktop/bank", "Bank"));
        let key = [(APP_KEY_HINT, Hint::Str("link/com.bank".into()))];
        assert_eq!(listed(&origin(&key, &inner)), ("link/com.bank", "Bank"));
    }

    #[test]
    fn a_note_without_any_name_is_from_other() {
        assert_eq!(listed(&origin(&[], &named("", None))), ("other", "Other"));
        let entry = [(DESKTOP_ENTRY_HINT, Hint::Str("Gone".into()))];
        assert_eq!(
            listed(&origin(&entry, &named("", None))),
            ("name:gone", "Gone")
        );
    }

    #[test]
    fn our_own_is_told_by_its_hint_unless_it_names_an_app() {
        let own = (OWN_HINT, Hint::Bool(true));
        assert_eq!(
            origin(std::slice::from_ref(&own), &named("Update", None)),
            Origin::mars(true)
        );
        let entry = (DESKTOP_ENTRY_HINT, Hint::Str("chat".into()));
        assert!(origin(&[own, entry], &named("", None)).sender().is_some());
    }

    #[test]
    fn a_very_long_name_is_cut() {
        let name = "é".repeat(5000);
        let long = origin(&[], &named(&name, None));
        assert_eq!(listed(&long).0.chars().count(), LONGEST);
        assert_eq!(listed(&long).1.chars().count(), LONGEST);
    }
}
