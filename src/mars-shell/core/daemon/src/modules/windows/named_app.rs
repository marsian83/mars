use serde::Serialize;
use serde_json::Value;

use super::glass::is_window_class;
use crate::util::desktop::{self, AppIndex};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct NamedApp {
    pub class: String,
    pub name: String,
    pub icon: String,
    pub app: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct SolidApps {
    pub chosen: Vec<NamedApp>,
    pub shipped: Vec<NamedApp>,
}

impl SolidApps {
    pub(super) async fn named(chosen: Vec<String>, shipped: String) -> SolidApps {
        tokio::task::spawn_blocking(move || {
            SolidApps::of(&chosen, &shipped, &desktop::installed_apps())
        })
        .await
        .unwrap_or_else(|error| {
            log::warn!("naming the always-solid apps: {error}");
            SolidApps::default()
        })
    }

    #[must_use]
    fn of(chosen: &[String], shipped: &str, apps: &AppIndex) -> SolidApps {
        let shipped: Vec<&str> = shipped.split_whitespace().collect();
        SolidApps {
            chosen: named_apps(chosen, apps),
            shipped: named_apps(&shipped, apps),
        }
    }
}

impl NamedApp {
    #[must_use]
    pub(super) fn of(class: &str, apps: &AppIndex) -> NamedApp {
        let entry = apps.entry_for(class);
        NamedApp {
            class: class.to_string(),
            name: entry.map_or_else(|| class.to_string(), |entry| entry.name.clone()),
            icon: entry
                .and_then(|entry| entry.icon.clone())
                .unwrap_or_default(),
            app: entry.map(|entry| entry.id.clone()),
        }
    }
}

#[must_use]
pub(super) fn named_apps<S: AsRef<str>>(classes: &[S], apps: &AppIndex) -> Vec<NamedApp> {
    classes
        .iter()
        .map(|class| NamedApp::of(class.as_ref(), apps))
        .collect()
}

#[must_use]
pub(super) fn open_apps(clients: &Value, solid: &[String], apps: &AppIndex) -> Vec<NamedApp> {
    let mut classes: Vec<&str> = Vec::new();
    let windows = clients.as_array().map(Vec::as_slice).unwrap_or_default();
    for window in windows {
        let Some(class) = window.get("class").and_then(Value::as_str) else {
            continue;
        };
        let solid_already = solid.iter().any(|app| app == class);
        if is_window_class(class) && !solid_already && !classes.contains(&class) {
            classes.push(class);
        }
    }
    let mut open = named_apps(&classes, apps);
    open.sort_by_cached_key(|app| app.name.to_lowercase());
    open
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::util::desktop::Entry;

    fn installed() -> AppIndex {
        AppIndex::of(&[
            Entry {
                id: "mpv.desktop".into(),
                name: "mpv Media Player".into(),
                icon: Some("mpv".into()),
                ..Entry::default()
            },
            Entry {
                id: "com.obsproject.Studio.desktop".into(),
                name: "OBS Studio".into(),
                icon: Some("com.obsproject.Studio".into()),
                ..Entry::default()
            },
            Entry {
                id: "bare.desktop".into(),
                name: "Bare".into(),
                ..Entry::default()
            },
        ])
    }

    #[test]
    fn a_class_takes_the_name_and_icon_of_its_desktop_entry() {
        let named = named_apps(&["mpv", "com.obsproject.Studio"], &installed());
        assert_eq!(
            named,
            [
                NamedApp {
                    class: "mpv".into(),
                    name: "mpv Media Player".into(),
                    icon: "mpv".into(),
                    app: Some("mpv.desktop".into()),
                },
                NamedApp {
                    class: "com.obsproject.Studio".into(),
                    name: "OBS Studio".into(),
                    icon: "com.obsproject.Studio".into(),
                    app: Some("com.obsproject.Studio.desktop".into()),
                },
            ]
        );
    }

    #[test]
    fn a_class_no_entry_knows_is_named_by_itself_with_no_icon() {
        let named = named_apps(&["steam_app_42", "bare"], &installed());
        assert_eq!(named[0].name, "steam_app_42");
        assert_eq!(named[0].icon, "");
        assert_eq!(named[0].app, None);
        assert_eq!(named[1].name, "Bare");
        assert_eq!(named[1].icon, "");
    }

    #[test]
    fn mars_s_own_list_stays_the_same_whatever_was_chosen() {
        let solid = SolidApps::of(&["bare".into()], "mpv\nzathura", &installed());
        let classes = |apps: &[NamedApp]| -> Vec<String> {
            apps.iter().map(|app| app.class.clone()).collect()
        };
        assert_eq!(classes(&solid.chosen), ["bare"]);
        assert_eq!(classes(&solid.shipped), ["mpv", "zathura"]);
    }

    #[test]
    fn open_apps_are_each_valid_class_once_minus_the_solid_ones_by_name() {
        let clients = json!([
            {"class": "zeta"},
            {"class": "mpv"},
            {"class": "Alpha"},
            {"class": "zeta"},
            {"class": ""},
            {"title": "no class"},
            {"class": "com.obsproject.Studio"},
            {"class": "two words"},
            {"class": "a|b"},
        ]);
        let solid = ["com.obsproject.Studio".to_string()];
        let open = open_apps(&clients, &solid, &installed());
        let classes: Vec<&str> = open.iter().map(|app| app.class.as_str()).collect();
        assert_eq!(classes, ["Alpha", "mpv", "zeta"]);
        assert!(open_apps(&json!({}), &[], &installed()).is_empty());
    }
}
