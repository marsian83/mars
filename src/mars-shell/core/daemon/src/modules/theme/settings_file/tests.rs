use std::env;
use std::fs;
use std::path::PathBuf;

use super::keys::{FILE_NAME, THEME, WALLPAPER};
use super::text_size::TextSize;
use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-settings-{}-{name}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    dir.join(FILE_NAME)
}

#[test]
fn writing_one_table_keeps_the_others_and_their_comments() {
    let path = scratch("keep");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
            &path,
            "# mine\n[theme]\nscheme = \"nord\"\n\n[sound]\nlimit = 1.5 # loud\n[wallpaper]\nfollow = false\n",
        )
        .unwrap();
    let settings = update_table(&path, THEME, &[("accent", Entry::Text("green".into()))]).unwrap();
    assert_eq!(
        settings.theme,
        ThemeChoice {
            scheme: Some("nord".into()),
            accent: Some("green".into())
        }
    );
    assert!(!settings.wallpaper.follow);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("# mine"), "{text}");
    assert!(text.contains("limit = 1.5 # loud"), "{text}");
    let leftovers = fs::read_dir(path.parent().unwrap()).unwrap().count();
    assert_eq!(leftovers, 1, "no temporary file stays behind");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_missing_file_is_made_and_defaults_fill_the_rest() {
    let path = scratch("new");
    let settings = update_table(
        &path,
        WALLPAPER,
        &[
            ("file", Entry::Text("/w/1.jpg".into())),
            ("follow", Entry::Flag(false)),
        ],
    )
    .unwrap();
    assert_eq!(settings.wallpaper.file, Some(PathBuf::from("/w/1.jpg")));
    assert!(!settings.wallpaper.follow);
    assert_eq!(settings.theme, ThemeChoice::default());
    let cleared = update_table(&path, WALLPAPER, &[("follow", Entry::Absent)]).unwrap();
    assert!(cleared.wallpaper.follow);
    assert!(!fs::read_to_string(&path).unwrap().contains("follow"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn your_pictures_and_the_wallpaper_effects_round_trip_in_their_order() {
    let path = scratch("yours");
    let pictures = vec![
        YourPicture {
            path: PathBuf::from("/w/yours/b.jpg"),
            name: "a \"quoted\" lake".into(),
            strength: Some(0.6),
        },
        YourPicture {
            path: PathBuf::from("/w/yours/a.png"),
            name: "dunes".into(),
            strength: None,
        },
    ];
    let settings = update_table(
        &path,
        WALLPAPER,
        &[
            (YOURS, your_pictures_entry(&pictures)),
            ("darken", Entry::Integer(35)),
            ("blur", Entry::Integer(140)),
        ],
    )
    .unwrap();
    assert_eq!(settings.wallpaper.yours, pictures);
    assert_eq!(settings.wallpaper.effects.darken, 35);
    assert_eq!(settings.wallpaper.effects.blur, 100);
    assert_eq!(read_settings(&path).unwrap().wallpaper.yours, pictures);
    let cleared = update_table(&path, WALLPAPER, &[(YOURS, your_pictures_entry(&[]))]).unwrap();
    assert!(cleared.wallpaper.yours.is_empty());
    assert!(!fs::read_to_string(&path).unwrap().contains("yours"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn your_pictures_read_as_a_list_of_tables_and_an_unreadable_list_is_marked() {
    let path = scratch("yours-tables");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let written = |text: &str| {
        fs::write(&path, text).unwrap();
        read_settings(&path).unwrap().wallpaper
    };
    let tables = written(
        "[[wallpaper.yours]]\npath = \"/w/yours/b.jpg\"\nname = \"lake\"\nstrength = 0.4\n\n[[wallpaper.yours]]\npath = \"/w/yours/a.png\"\nname = \"dunes\"\n",
    );
    assert_eq!(
        tables.yours,
        [
            YourPicture {
                path: PathBuf::from("/w/yours/b.jpg"),
                name: "lake".into(),
                strength: Some(0.4),
            },
            YourPicture {
                path: PathBuf::from("/w/yours/a.png"),
                name: "dunes".into(),
                strength: None,
            },
        ]
    );
    assert!(!tables.yours_unreadable);
    assert!(!written("[wallpaper]\nfollow = true\n").yours_unreadable);
    for unreadable in [
        "[wallpaper]\nyours = \"/w/yours/a.png\"\n",
        "[wallpaper]\nyours = [{ path = \"/w/yours/a.png\" }]\n",
        "[wallpaper]\nyours = [\"/w/yours/a.png\"]\n",
    ] {
        let wallpaper = written(unreadable);
        assert!(wallpaper.yours_unreadable, "{unreadable}");
        assert!(wallpaper.yours.is_empty(), "{unreadable}");
    }
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_sounds_table_and_its_picks_round_trip_beside_the_others() {
    let path = scratch("sounds");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[theme]\nscheme = \"nord\" # mine\n[wallpaper]\nfollow = false\n",
    )
    .unwrap();
    assert_eq!(
        read_settings(&path).unwrap().sounds,
        SoundsSetting::default()
    );
    update_table(
        &path,
        SOUNDS,
        &[
            ("theme", Entry::Text("ocean".into())),
            (NOTIFICATIONS_VOLUME, Entry::Number(0.4)),
        ],
    )
    .unwrap();
    let before_system_volume = read_settings(&path).unwrap().sounds;
    assert!(
        (before_system_volume.system_volume - 0.3).abs() < f64::EPSILON,
        "a missing system volume is the default, whatever the notifications volume"
    );
    update_table(&path, SOUNDS, &[(SYSTEM_VOLUME, Entry::Number(0.25))]).unwrap();
    let settings = update_table(
        &path,
        SOUND_PICKS,
        &[
            ("message", Entry::Text("yaru".into())),
            ("x-mars-key", Entry::Text("none".into())),
        ],
    )
    .unwrap();
    assert_eq!(settings.sounds.theme.as_deref(), Some("ocean"));
    assert!((settings.sounds.notifications_volume - 0.4).abs() < f64::EPSILON);
    assert!((settings.sounds.system_volume - 0.25).abs() < f64::EPSILON);
    let picks: Vec<(&str, &str)> = settings
        .sounds
        .picks
        .iter()
        .map(|(event, pick)| (event.as_str(), pick.as_str()))
        .collect();
    assert_eq!(picks, [("message", "yaru"), ("x-mars-key", "none")]);
    let cleared = update_table(&path, SOUND_PICKS, &[("message", Entry::Absent)]).unwrap();
    assert_eq!(cleared.sounds.picks.len(), 1);
    assert_eq!(cleared.theme.scheme.as_deref(), Some("nord"));
    assert!(!cleared.wallpaper.follow);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
    assert!(text.contains("[sounds.pick]"), "{text}");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_browser_table_defaults_on_and_round_trips_beside_the_others() {
    let path = scratch("browser");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
    let defaults = read_settings(&path).unwrap().browser;
    assert_eq!(defaults, BrowserSetting::default());
    assert!(defaults.follow_theme && defaults.translucent && defaults.sites);
    assert!(defaults.site_on("youtube"));
    let settings = update_table(&path, BROWSER, &[(TRANSLUCENT, Entry::Flag(false))]).unwrap();
    assert!(settings.browser.follow_theme && !settings.browser.translucent);
    let settings = update_table(&path, BROWSER, &[(FOLLOW_THEME, Entry::Flag(false))]).unwrap();
    assert!(!settings.browser.follow_theme && !settings.browser.translucent);
    let settings = update_table(&path, BROWSER, &[(SITES, Entry::Flag(false))]).unwrap();
    assert!(!settings.browser.sites);
    let settings = update_table(&path, BROWSER_SITES, &[("youtube", Entry::Flag(false))]).unwrap();
    assert!(!settings.browser.site_on("youtube"));
    assert!(settings.browser.site_on("elsewhere"));
    assert!(!settings.browser.sites, "{:?}", settings.browser);
    let settings = update_table(
        &path,
        BROWSER_FEATURES,
        &[("pull_to_reload", Entry::Flag(false))],
    )
    .unwrap();
    assert!(!settings.browser.feature_on("pull_to_reload"));
    assert!(settings.browser.feature_on("send_to_device"));
    assert_eq!(settings.browser.scroll_to_top, TopButton::BottomRight);
    for (entry, place) in [
        (Entry::Text("top_center".into()), TopButton::TopCenter),
        (Entry::Flag(false), TopButton::Nowhere),
        (Entry::Flag(true), TopButton::BottomRight),
        (Entry::Text("elsewhere".into()), TopButton::BottomRight),
        (Entry::Absent, TopButton::BottomRight),
    ] {
        let settings = update_table(&path, BROWSER_FEATURES, &[(SCROLL_TO_TOP, entry)]).unwrap();
        assert_eq!(settings.browser.scroll_to_top, place);
        assert!(!settings.browser.feature_on("pull_to_reload"));
    }
    assert!(!settings.browser.site_on("youtube"));
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
    assert!(
        text.contains("[browser]\ntranslucent = false\nfollow_theme = false\nsites = false\n"),
        "{text}"
    );
    assert!(text.contains("[browser.site]\nyoutube = false\n"), "{text}");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_apps_table_defaults_on_and_round_trips_apart_from_the_browsers() {
    let path = scratch("apps");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
    assert!(read_settings(&path).unwrap().apps.follow_theme);
    let settings = update_table(&path, APPS, &[(FOLLOW_THEME, Entry::Flag(false))]).unwrap();
    assert!(!settings.apps.follow_theme);
    assert!(settings.browser.follow_theme);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
    assert!(text.contains("[apps]\nfollow_theme = false\n"), "{text}");
    assert_eq!(settings.apps.icon_color, IconColor::Original);
    let tinted = Entry::Text(IconColor::Tinted.name().into());
    let settings = update_table(&path, APPS, &[(ICON_COLOR, tinted)]).unwrap();
    assert_eq!(settings.apps.icon_color, IconColor::Tinted);
    let unknown = Entry::Text("neon".into());
    let settings = update_table(&path, APPS, &[(ICON_COLOR, unknown)]).unwrap();
    assert_eq!(settings.apps.icon_color, IconColor::Original);
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_font_tables_round_trip_and_need_both_keys() {
    let path = scratch("fonts");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[theme]\nscheme = \"nord\" # mine\n\n[fonts.code]\nid = \"fira-code\"\n",
    )
    .unwrap();
    assert_eq!(read_settings(&path).unwrap().fonts, FontsSetting::default());
    let settings = update_table(
        &path,
        TEXT_FONT_TABLE,
        &[
            (FONT_ID, Entry::Text("file".into())),
            (FONT_FAMILY, Entry::Text("My Font".into())),
        ],
    )
    .unwrap();
    assert_eq!(
        settings.fonts.text,
        Some(FontChoice {
            id: "file".into(),
            family: "My Font".into()
        })
    );
    assert_eq!(settings.fonts.code, None, "a family is needed too");
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("[fonts.text]\nid = \"file\"\nfamily = \"My Font\"\n"),
        "{text}"
    );
    assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
    let cleared = update_table(
        &path,
        TEXT_FONT_TABLE,
        &[(FONT_ID, Entry::Absent), (FONT_FAMILY, Entry::Absent)],
    )
    .unwrap();
    assert_eq!(cleared.fonts, FontsSetting::default());
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_text_size_sits_beside_the_font_tables_and_reads_only_as_a_stop() {
    let path = scratch("text-size");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[fonts.text]\nid = \"inter\" # mine\nfamily = \"Inter\"\n",
    )
    .unwrap();
    assert_eq!(
        read_settings(&path).unwrap().fonts.size,
        TextSize::default()
    );
    let settings = update_table(&path, FONTS, &[(FONT_SIZE, Entry::Number(1.3))]).unwrap();
    assert_eq!(settings.fonts.size, TextSize::from_factor(1.3).unwrap());
    assert_eq!(settings.fonts.text.unwrap().family, "Inter");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("size = 1.3"), "{text}");
    assert!(text.contains("id = \"inter\" # mine"), "{text}");
    for off_step in ["1.2", "true", "\"1.3\"", "2"] {
        fs::write(&path, format!("[fonts]\nsize = {off_step}\n")).unwrap();
        assert_eq!(
            read_settings(&path).unwrap().fonts.size,
            TextSize::default(),
            "{off_step}"
        );
    }
    fs::write(&path, "[fonts]\nsize = 1\n").unwrap();
    assert!(read_settings(&path).unwrap().fonts.size.is_default());
    let cleared = update_table(&path, FONTS, &[(FONT_SIZE, Entry::Absent)]).unwrap();
    assert!(cleared.fonts.size.is_default());
    assert!(!fs::read_to_string(&path).unwrap().contains("size"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_terminal_prompt_round_trips_beside_the_others() {
    let path = scratch("terminal");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
    assert_eq!(read_settings(&path).unwrap().terminal.prompt, None);
    let settings =
        update_table(&path, TERMINAL, &[(PROMPT, Entry::Text("agnoster".into()))]).unwrap();
    assert_eq!(settings.terminal.prompt.as_deref(), Some("agnoster"));
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("[terminal]\nprompt = \"agnoster\"\n"),
        "{text}"
    );
    assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_windows_table_defaults_on_and_round_trips_beside_the_others() {
    let path = scratch("windows");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
    assert_eq!(
        read_settings(&path).unwrap().windows,
        WindowsSetting::default()
    );
    let settings = update_table(
        &path,
        WINDOWS,
        &[
            (THROW, Entry::Flag(false)),
            (THROW_CARRY, Entry::Text("far".into())),
        ],
    )
    .unwrap();
    assert!(!settings.windows.throw);
    assert_eq!(settings.windows.throw_carry.as_deref(), Some("far"));
    assert!(settings.windows.press && settings.windows.focus_follows_pointer);
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("[windows]\nthrow = false\nthrow_carry = \"far\"\n"),
        "{text}"
    );
    assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_layout_keys_round_trip_and_snapping_defaults_on() {
    let path = scratch("layout");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let settings = update_table(
        &path,
        WINDOWS,
        &[
            (LAYOUT, Entry::Text("scrolling".into())),
            (SCROLLING_FOCUS, Entry::Text("centre".into())),
            (SWITCHER, Entry::Text("orbit".into())),
        ],
    )
    .unwrap();
    assert_eq!(settings.windows.layout.as_deref(), Some("scrolling"));
    assert_eq!(settings.windows.scrolling_focus.as_deref(), Some("centre"));
    assert_eq!(settings.windows.switcher.as_deref(), Some("orbit"));
    assert_eq!(settings.windows.tiling_new_window, None);
    assert_eq!(settings.windows.floating_snap, None);
    let settings = update_table(&path, WINDOWS, &[(FLOATING_SNAP, Entry::Flag(false))]).unwrap();
    assert_eq!(settings.windows.floating_snap, Some(false));
    assert_eq!(settings.windows.layout.as_deref(), Some("scrolling"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_pointer_table_round_trips_beside_the_others() {
    let path = scratch("pointer");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[theme]\nscheme = \"nord\" # mine\n").unwrap();
    assert_eq!(
        read_settings(&path).unwrap().pointer,
        PointerSetting::default()
    );
    let settings = update_table(
        &path,
        POINTER,
        &[
            (POINTER_THEME, Entry::Text("phinger".into())),
            (POINTER_COLOUR, Entry::Text("custom".into())),
            (POINTER_FILL, Entry::Text("#112233".into())),
            (POINTER_OUTLINE, Entry::Text("#FFFFFF".into())),
            (POINTER_SIZE, Entry::Integer(48)),
        ],
    )
    .unwrap();
    assert_eq!(
        settings.pointer,
        PointerSetting {
            theme: Some("phinger".into()),
            colour: Some("custom".into()),
            fill: Some("#112233".into()),
            outline: Some("#FFFFFF".into()),
            size: Some(48),
        }
    );
    let cleared = update_table(
        &path,
        POINTER,
        &[
            (POINTER_COLOUR, Entry::Text("dark".into())),
            (POINTER_FILL, Entry::Absent),
            (POINTER_OUTLINE, Entry::Absent),
        ],
    )
    .unwrap();
    assert_eq!(cleared.pointer.fill, None);
    assert_eq!(cleared.pointer.size, Some(48));
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("[pointer]\ntheme = \"phinger\"\ncolour = \"dark\"\nsize = 48\n"),
        "{text}"
    );
    assert!(text.contains("scheme = \"nord\" # mine"), "{text}");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_fingerprint_table_defaults_unlock_on_and_round_trips_its_names() {
    let path = scratch("fingerprint");
    assert_eq!(
        settings_or_default(&path).fingerprint,
        FingerprintSetting::default()
    );
    let names = vec![
        ("left-thumb".to_string(), "Work \"desk\"".to_string()),
        ("right-index-finger".to_string(), "Home".to_string()),
    ];
    let settings = update_table(
        &path,
        FINGERPRINT,
        &[
            (FINGERPRINT_UNLOCK, Entry::Flag(false)),
            (FINGERPRINT_NAMES, Entry::TextTable(names)),
        ],
    )
    .unwrap();
    assert!(!settings.fingerprint.unlock);
    assert_eq!(settings.fingerprint.names["left-thumb"], "Work \"desk\"");
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("[fingerprint.names]")
    );
    let renamed = update_table(
        &path,
        FINGERPRINT,
        &[(
            FINGERPRINT_NAMES,
            Entry::TextTable(vec![("right-index-finger".into(), "Home".into())]),
        )],
    )
    .unwrap();
    assert_eq!(renamed.fingerprint.names.len(), 1);
    assert!(!renamed.fingerprint.unlock);
    let cleared = update_table(&path, FINGERPRINT, &[(FINGERPRINT_NAMES, Entry::Absent)]).unwrap();
    assert!(cleared.fingerprint.names.is_empty());
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_broken_file_is_never_overwritten() {
    let path = scratch("broken");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[theme\nscheme = ").unwrap();
    let refused = update_table(&path, THEME, &[("scheme", Entry::Text("nord".into()))]);
    assert!(matches!(refused, Err(SettingsError::Broken { .. })));
    assert_eq!(fs::read_to_string(&path).unwrap(), "[theme\nscheme = ");
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
