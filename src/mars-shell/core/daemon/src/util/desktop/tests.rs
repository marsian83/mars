use super::entry_file::entry;
use super::environment::variants;

use super::*;

#[test]
fn language_variants_as_glib_makes_them() {
    assert_eq!(
        variants("de_DE.UTF-8"),
        ["de_DE.UTF-8", "de_DE", "de.UTF-8", "de"]
    );
    assert_eq!(variants("C"), ["C"]);
}

fn listed(id: &str, name: &str, wm_class: Option<&str>) -> Entry {
    Entry {
        id: id.into(),
        name: name.into(),
        display_name: name.into(),
        icon: Some(id.trim_end_matches(".desktop").into()),
        wm_class: wm_class.map(String::from),
        ..Entry::default()
    }
}

#[test]
fn window_classes_start_with_the_startup_class_then_the_names_a_window_may_have() {
    let mut zen = listed("zen.desktop", "Zen Browser", Some("zen"));
    zen.executable = "/opt/zen-browser-bin/zen-bin".into();
    assert_eq!(zen.window_classes(), ["zen", "zen-bin"]);
    let mut ghostty = listed("com.mitchellh.ghostty.desktop", "Ghostty", None);
    ghostty.executable = "/usr/bin/ghostty".into();
    assert_eq!(
        ghostty.window_classes(),
        ["com.mitchellh.ghostty", "ghostty"]
    );
}

fn name_for(index: &AppIndex, identifier: &str) -> Option<String> {
    index.app_for(identifier).map(|app| app.name)
}

#[test]
fn an_icon_is_an_apps_by_its_entry_or_by_a_name_the_app_goes_by() {
    let mut mail = listed("org.example.Mail.desktop", "Mail", None);
    mail.icon = Some("mail-app".into());
    let index = AppIndex::of(&[mail]);
    assert!(index.has_icon("mail-app"));
    assert!(index.has_icon("org.example.Mail"));
    for not_an_apps in ["dialog-warning", "battery-low", ""] {
        assert!(!index.has_icon(not_an_apps), "{not_an_apps}");
    }
}

#[test]
fn an_app_is_found_by_any_of_the_names_it_goes_by() {
    let index = AppIndex::of(&[
        listed("org.mozilla.firefox.desktop", "Firefox", None),
        listed("com.mitchellh.ghostty.desktop", "Ghostty", None),
        listed("code.desktop", "Code", Some("Code")),
        listed("spotify.desktop", "Spotify", None),
    ]);
    assert_eq!(
        name_for(&index, "org.mozilla.firefox.desktop").as_deref(),
        Some("Firefox")
    );
    assert_eq!(
        name_for(&index, "org.mozilla.firefox").as_deref(),
        Some("Firefox")
    );
    assert_eq!(name_for(&index, "firefox").as_deref(), Some("Firefox"));
    assert_eq!(name_for(&index, "Ghostty").as_deref(), Some("Ghostty"));
    assert_eq!(name_for(&index, "code").as_deref(), Some("Code"));
    assert_eq!(name_for(&index, "spotify-bin").as_deref(), Some("Spotify"));
    assert_eq!(name_for(&index, "com.spotify.Client").as_deref(), None);
    assert_eq!(name_for(&index, "").as_deref(), None);
}

#[test]
fn a_program_names_the_one_shown_app_it_starts() {
    let starting = |id: &str, name: &str, executable: &str, no_display: bool| Entry {
        executable: executable.into(),
        no_display,
        ..listed(id, name, None)
    };
    let index = AppIndex::of(&[
        starting(
            "com.microsoft.VSCode.desktop",
            "Visual Studio Code",
            "code",
            false,
        ),
        starting(
            "com.microsoft.VSCode.UrlHandler.desktop",
            "URL Handler",
            "code",
            true,
        ),
        starting("one.desktop", "One", "/usr/bin/env", false),
        starting("two.desktop", "Two", "env", false),
    ]);
    assert_eq!(
        name_for(&index, "code").as_deref(),
        Some("Visual Studio Code")
    );
    assert_eq!(name_for(&index, "env").as_deref(), None);
}

#[test]
fn a_quoted_program_names_its_app_without_the_quotes() {
    let text = "[Desktop Entry]\nType=Application\nName=Tool\nExec=\"/bin/sh\" %U\n";
    let tool = entry("tool.desktop", text, &[], &[]).unwrap();
    assert_eq!(tool.executable, "/bin/sh");
    assert_eq!(tool.window_classes(), ["tool", "sh"]);
    let index = AppIndex::of(&[tool]);
    assert_eq!(name_for(&index, "sh").as_deref(), Some("Tool"));
}

#[test]
fn a_window_class_names_its_app_before_another_apps_short_name() {
    let index = AppIndex::of(&[
        listed("org.gnome.Terminal.desktop", "Terminal", None),
        listed("kitty.desktop", "kitty", Some("terminal")),
    ]);
    assert_eq!(name_for(&index, "terminal").as_deref(), Some("kitty"));
}
