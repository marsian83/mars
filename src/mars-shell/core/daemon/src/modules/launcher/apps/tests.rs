use serde_json::json;

use super::*;

fn settings_app() -> Apps {
    let entry = Entry {
        id: "com.marslinux.settings.desktop".into(),
        name: "Settings".into(),
        icon: Some("com.marslinux.settings".into()),
        ..Entry::default()
    };
    Apps::load(vec![entry], &[], Uses::default())
}

fn window(address: &str, title: &str) -> Value {
    json!({"address": address, "class": "com.marslinux.settings", "title": title,
               "workspace": {"name": "5"}, "focusHistoryID": 0})
}

fn found(apps: &Apps) -> Vec<String> {
    apps.rows(&["settings".into()], 0.0)
        .iter()
        .map(|row| row.key.clone())
        .collect()
}

#[test]
fn an_only_window_titled_as_its_app_is_the_apps_row_alone() {
    let mut apps = settings_app();
    apps.set_windows(&[window("0x1", "Settings")]);
    assert_eq!(found(&apps), ["app:com.marslinux.settings.desktop"]);

    apps.set_windows(&[window("0x1", "Settings"), window("0x2", "Settings")]);
    assert_eq!(found(&apps).len(), 3);
}
