use serde_json::json;

use super::*;

fn settings_app() -> Apps {
    let entry = Entry {
        id: "com.marslinux.settings.desktop".into(),
        name: "Settings".into(),
        icon: Some("preferences-system".into()),
        glyph: Some("\u{F0493}".into()),
        ..Entry::default()
    };
    Apps::load(vec![entry], &[], Uses::default())
}

fn window(address: &str, title: &str) -> Value {
    json!({"address": address, "class": "com.marslinux.settings", "title": title,
               "workspace": {"name": "5"}, "focusHistoryID": 0})
}

fn found(apps: &Apps) -> Vec<(String, String)> {
    apps.rows(&["settings".into()], 0.0)
        .iter()
        .map(|row| (row.key.clone(), row.wire()["lead"]["glyph"].to_string()))
        .collect()
}

#[test]
fn an_app_with_a_glyph_leads_with_it_instead_of_its_icon() {
    let rows = settings_app().rows(&["settings".into()], 0.0);
    let lead = &rows[0].wire()["lead"];
    assert_eq!(lead["glyph"], "\u{F0493}");
    assert!(lead.get("icons").is_none(), "{lead}");
}

#[test]
fn an_only_window_titled_as_its_app_is_the_apps_row_alone() {
    let mut apps = settings_app();
    apps.set_windows(&[window("0x1", "Settings")]);
    let keys: Vec<String> = found(&apps).into_iter().map(|(key, _)| key).collect();
    assert_eq!(keys, ["app:com.marslinux.settings.desktop"]);

    apps.set_windows(&[window("0x1", "Settings"), window("0x2", "Settings")]);
    assert_eq!(found(&apps).len(), 3);
}
