use super::*;

fn saved_with(look: Look, choice: &str) -> WindowsSetting {
    WindowsSetting {
        glass: Some(choice.into()),
        glass_focused: Some(look.focused),
        glass_others: Some(look.others),
        glass_blur: Some(look.blur),
        glass_darken: Some(look.darken),
        glass_bend: Some(look.bend),
        glass_rim: Some(look.rim),
        ..WindowsSetting::default()
    }
}

#[test]
fn nothing_in_the_file_reads_as_frosted_as_the_lua_reads_it() {
    let saved = WindowsSetting::default();
    assert_eq!(Look::in_effect(&saved), FROSTED);
    assert_eq!(GLASSES.in_effect(saved.glass.as_deref()), "frosted");
    assert_eq!(GLASSES.in_effect(Some("frosty")), "frosted");
    assert_eq!(
        solid_apps_in_effect(&saved),
        [
            "mpv",
            "imv",
            "vlc",
            "org.kde.kdenlive",
            "com.obsproject.Studio",
            "steam"
        ]
    );
    let empty = WindowsSetting {
        solid_apps: Some(String::new()),
        ..WindowsSetting::default()
    };
    assert!(solid_apps_in_effect(&empty).is_empty());
}

#[test]
fn the_published_presets_are_the_numbers_each_choice_writes() {
    let saved = WindowsSetting::default();
    let published = Look::in_effect(&saved).published(&saved, false);
    let presets = published["presets"].as_object().unwrap();
    let mut names: Vec<&str> = presets.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["clear", "frosted", "solid"]);
    for (name, numbers) in presets {
        let written = entries(&json!({"glass": name}), &saved).unwrap();
        for (key, field) in [
            (GLASS_FOCUSED, "focused"),
            (GLASS_OTHERS, "others"),
            (GLASS_BLUR, "blur"),
            (GLASS_DARKEN, "darken"),
            (GLASS_BEND, "bend"),
        ] {
            let number = numbers[field].as_i64().unwrap();
            assert!(
                written.contains(&(key, Entry::Integer(number))),
                "{name} {field}"
            );
        }
        let rim = numbers["rim"].as_bool().unwrap();
        assert!(
            written.contains(&(GLASS_RIM, Entry::Flag(rim))),
            "{name} rim"
        );
    }
    assert_eq!(presets["frosted"]["focused"], 93);
    assert_eq!(published["choice"], "frosted");
    assert_eq!(published["focused"], 93);
    assert_eq!(published["bend_installed"], json!(false));
}

#[test]
fn the_shells_ground_follows_the_opacity_down_to_a_floor_set_by_the_plugin() {
    assert_eq!(ground(FROSTED.focused, true), 85);
    assert_eq!(ground(FROSTED.focused, false), 85);
    assert_eq!(ground(100, true), 100);
    assert_eq!(ground(CLEAR.focused, true), 31);
    assert_eq!(ground(CLEAR.focused, false), 45);
    let published =
        Look::in_effect(&WindowsSetting::default()).published(&WindowsSetting::default(), true);
    assert_eq!(published["ground"], 85);
    assert_eq!(published["presets"]["clear"]["others_ground"], 10);
}

#[test]
fn a_panel_shows_as_much_edge_as_a_clear_window_shows_through_its_face() {
    assert_eq!(panel_edge(CLEAR.focused), 100);
    assert_eq!(panel_edge(85), 100);
    assert_eq!(panel_edge(MOST_GROUND), 100);
    assert_eq!(panel_edge(LEAST_GROUND_WITH_BEND), 24);
    assert_eq!(panel_edge(56), 50);
}

#[test]
fn the_look_after_a_change_is_the_saved_look_with_the_written_numbers() {
    let saved = saved_with(CLEAR, "clear");
    let written = entries(&json!({"glass": "solid"}), &saved).unwrap();
    assert_eq!(Look::after(&saved, &written), SOLID);
    let written = entries(&json!({"glass_rim": false}), &saved).unwrap();
    assert_eq!(
        Look::after(&saved, &written),
        Look {
            rim: false,
            ..CLEAR
        }
    );
    assert_eq!(Look::after(&saved, &[]), CLEAR);
}

#[test]
fn a_number_outside_its_range_in_the_file_reads_at_the_nearest_end() {
    let saved = WindowsSetting {
        glass_focused: Some(10),
        glass_darken: Some(99),
        ..WindowsSetting::default()
    };
    let look = Look::in_effect(&saved);
    assert_eq!((look.focused, look.darken), (50, 60));
}

#[test]
fn a_preset_writes_its_choice_and_its_numbers() {
    let asked = entries(&json!({"glass": "clear"}), &WindowsSetting::default()).unwrap();
    let mut expected = vec![(GLASS, Entry::Text("clear".into()))];
    expected.extend(CLEAR.entries());
    assert_eq!(asked, expected);
}

#[test]
fn custom_alone_writes_only_the_choice() {
    let saved = saved_with(CLEAR, "clear");
    let asked = entries(&json!({"glass": "custom"}), &saved).unwrap();
    assert_eq!(asked, [(GLASS, Entry::Text("custom".into()))]);
}

#[test]
fn a_number_or_the_rim_writes_itself_and_makes_the_glass_custom() {
    let saved = saved_with(CLEAR, "clear");
    let asked = entries(&json!({"glass_focused": 80}), &saved).unwrap();
    let mut expected = vec![(GLASS, Entry::Text("custom".into()))];
    expected.extend(
        Look {
            focused: 80,
            ..CLEAR
        }
        .entries(),
    );
    assert_eq!(asked, expected);
    let asked = entries(&json!({"glass_rim": false}), &saved).unwrap();
    assert!(asked.contains(&(GLASS_RIM, Entry::Flag(false))));
    assert_eq!(asked[0], (GLASS, Entry::Text("custom".into())));
}

#[test]
fn a_number_beside_a_preset_changes_that_preset() {
    let asked = entries(
        &json!({"glass": "solid", "glass_blur": 40}),
        &saved_with(CLEAR, "clear"),
    )
    .unwrap();
    assert!(asked.contains(&(GLASS_BLUR, Entry::Integer(40))));
    assert!(asked.contains(&(GLASS_FOCUSED, Entry::Integer(SOLID.focused))));
    assert_eq!(asked[0], (GLASS, Entry::Text("custom".into())));
}

#[test]
fn a_wrong_choice_number_or_rim_is_a_bad_request() {
    let saved = WindowsSetting::default();
    for wrong in [
        json!({"glass": "milky"}),
        json!({"glass": 1}),
        json!({"glass_focused": 49}),
        json!({"glass_focused": 101}),
        json!({"glass_others": 39}),
        json!({"glass_blur": -1}),
        json!({"glass_darken": 61}),
        json!({"glass_bend": 101}),
        json!({"glass_bend": 5.5}),
        json!({"glass_blur": "40"}),
        json!({"glass_rim": 1}),
    ] {
        assert_eq!(
            entries(&wrong, &saved).unwrap_err().code,
            "bad_request",
            "{wrong}"
        );
    }
}

#[test]
fn solid_apps_are_deduped_and_stored_space_separated() {
    let asked = entries(
        &json!({"solid_apps": ["mpv", "org.kde.kdenlive", "mpv", "a-b_c"]}),
        &WindowsSetting::default(),
    )
    .unwrap();
    assert_eq!(
        asked,
        [(SOLID_APPS, Entry::Text("mpv org.kde.kdenlive a-b_c".into()))]
    );
    let none = entries(&json!({"solid_apps": []}), &WindowsSetting::default()).unwrap();
    assert_eq!(none, [(SOLID_APPS, Entry::Text(String::new()))]);
}

#[test]
fn solid_apps_with_bad_classes_or_too_many_are_a_bad_request() {
    let many: Vec<String> = (0..=MAX_SOLID_APPS)
        .map(|index| format!("app{index}"))
        .collect();
    for wrong in [
        json!({"solid_apps": "mpv"}),
        json!({"solid_apps": [""]}),
        json!({"solid_apps": ["two words"]}),
        json!({"solid_apps": ["a\"b"]}),
        json!({"solid_apps": ["a|b"]}),
        json!({"solid_apps": [3]}),
        json!({"solid_apps": many}),
    ] {
        assert_eq!(
            entries(&wrong, &WindowsSetting::default())
                .unwrap_err()
                .code,
            "bad_request",
            "{wrong}"
        );
    }
}
