use super::*;

fn windows(look: Look, bend_installed: bool) -> WindowsGlass {
    WindowsGlass {
        look,
        bend_installed,
    }
}

fn clear_windows() -> Look {
    Look {
        focused: 78,
        others: 70,
        blur: 50,
        darken: 55,
        bend: 100,
        rim: true,
    }
}

fn saved_following(look: Look) -> WindowsSetting {
    WindowsSetting {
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
fn nothing_in_the_file_follows_frosted_windows_as_the_lua_reads_it() {
    let saved = WindowsSetting::default();
    assert_eq!(choice_in_effect(&saved), FOLLOW);
    assert_eq!(PanelLook::in_effect(&saved, true), FROSTED);
    assert_eq!(PanelLook::in_effect(&saved, false), FROSTED);
    assert_eq!(PanelLook::saved(&saved), FROSTED);
}

#[test]
fn following_takes_the_windows_numbers_and_a_ground_from_the_focused_opacity() {
    let saved = saved_following(clear_windows());
    let with_bend = PanelLook::in_effect(&saved, true);
    assert_eq!(
        with_bend,
        PanelLook {
            ground: 31,
            darken: 55,
            bend: 100,
            rim: true
        }
    );
    assert_eq!(PanelLook::in_effect(&saved, false).ground, 45);
    let solid = WindowsSetting {
        glass_focused: Some(100),
        ..WindowsSetting::default()
    };
    assert_eq!(PanelLook::in_effect(&solid, true).ground, 100);
    let a_little_clearer = WindowsSetting {
        glass_focused: Some(90),
        ..WindowsSetting::default()
    };
    assert_eq!(PanelLook::in_effect(&a_little_clearer, true).ground, 74);
}

#[test]
fn a_ground_under_the_floor_reads_at_the_floor_without_the_plugin() {
    let saved = WindowsSetting {
        panel_glass: Some("clear".into()),
        panel_ground: Some(10),
        ..WindowsSetting::default()
    };
    assert_eq!(PanelLook::in_effect(&saved, true).ground, 10);
    assert_eq!(PanelLook::in_effect(&saved, false).ground, 45);
}

#[test]
fn a_windows_change_while_following_writes_the_panel_numbers() {
    let saved = WindowsSetting::default();
    let asked = entries(
        &json!({"glass": "clear"}),
        &saved,
        &windows(clear_windows(), true),
    )
    .unwrap();
    assert_eq!(asked, PanelLook::following(clear_windows(), true).entries());
    let unchanged = entries(&json!({}), &saved, &windows(Look::in_effect(&saved), true));
    assert_eq!(unchanged.unwrap(), []);
}

#[test]
fn a_windows_change_leaves_a_panel_look_of_its_own_alone() {
    let saved = WindowsSetting {
        panel_glass: Some("solid".into()),
        ..WindowsSetting::default()
    };
    let asked = entries(
        &json!({"glass_focused": 70, "glass_rim": true}),
        &saved,
        &windows(clear_windows(), true),
    )
    .unwrap();
    assert_eq!(asked, []);
}

#[test]
fn follow_or_a_preset_writes_its_choice_and_its_numbers() {
    let saved = WindowsSetting::default();
    let asked = entries(
        &json!({"panel_glass": "clear"}),
        &saved,
        &windows(Look::in_effect(&saved), false),
    )
    .unwrap();
    let mut expected = vec![(PANEL_GLASS, Entry::Text("clear".into()))];
    expected.extend(CLEAR.entries());
    assert_eq!(asked, expected);
    assert!(asked.contains(&(PANEL_EDGE, Entry::Integer(24))));
    let asked = entries(
        &json!({"panel_glass": "follow"}),
        &saved,
        &windows(clear_windows(), false),
    )
    .unwrap();
    let mut expected = vec![(PANEL_GLASS, Entry::Text(FOLLOW.into()))];
    expected.extend(PanelLook::following(clear_windows(), false).entries());
    assert_eq!(asked, expected);
}

#[test]
fn custom_keeps_the_numbers_in_effect() {
    let saved = saved_following(clear_windows());
    let asked = entries(
        &json!({"panel_glass": "custom"}),
        &saved,
        &windows(clear_windows(), true),
    )
    .unwrap();
    let mut expected = vec![(PANEL_GLASS, Entry::Text(CUSTOM.into()))];
    expected.extend(PanelLook::following(clear_windows(), true).entries());
    assert_eq!(asked, expected);
}

#[test]
fn a_number_or_the_rim_writes_itself_and_makes_the_panel_glass_custom() {
    let saved = WindowsSetting::default();
    let asked = entries(
        &json!({"panel_ground": 60}),
        &saved,
        &windows(Look::in_effect(&saved), true),
    )
    .unwrap();
    let mut expected = vec![(PANEL_GLASS, Entry::Text(CUSTOM.into()))];
    expected.extend(
        PanelLook {
            ground: 60,
            ..FROSTED
        }
        .entries(),
    );
    assert_eq!(asked, expected);
    let asked = entries(
        &json!({"panel_glass": "solid", "panel_rim": true}),
        &saved,
        &windows(Look::in_effect(&saved), true),
    )
    .unwrap();
    assert_eq!(asked[0], (PANEL_GLASS, Entry::Text(CUSTOM.into())));
    assert!(asked.contains(&(PANEL_RIM, Entry::Flag(true))));
    assert!(asked.contains(&(PANEL_EDGE, Entry::Integer(100))));
    assert!(asked.contains(&(PANEL_GROUND, Entry::Integer(SOLID.ground))));
}

#[test]
fn the_published_presets_are_the_numbers_each_choice_writes() {
    let saved = WindowsSetting::default();
    let published = PanelLook::in_effect(&saved, true).published(&saved, true);
    let presets = published["presets"].as_object().unwrap();
    for (name, numbers) in presets {
        let written = entries(
            &json!({"panel_glass": name}),
            &saved,
            &windows(Look::in_effect(&saved), true),
        )
        .unwrap();
        for (key, field) in [
            (PANEL_GROUND, "ground"),
            (PANEL_DARKEN, "darken"),
            (PANEL_BEND, "bend"),
        ] {
            let number = numbers[field].as_i64().unwrap();
            assert!(
                written.contains(&(key, Entry::Integer(number))),
                "{name} {field}"
            );
        }
    }
    assert_eq!(published["choice"], FOLLOW);
    assert_eq!(published["ground"], 85);
    assert_eq!(published["least_ground"], 10);
}

#[test]
fn a_saved_edge_missing_or_out_of_step_with_the_ground_in_effect_is_caught_up() {
    let mut saved = WindowsSetting::default();
    assert_eq!(edge_out_of_step(&saved, true), None);
    saved.panel_glass = Some(CUSTOM.into());
    saved.panel_ground = Some(10);
    assert_eq!(edge_out_of_step(&saved, true), Some(24));
    saved.panel_edge = Some(24);
    assert_eq!(edge_out_of_step(&saved, true), None);
    let floor_without_lens = glass::panel_edge(glass::least_ground(false));
    assert_eq!(edge_out_of_step(&saved, false), Some(floor_without_lens));
    saved.panel_edge = None;
    assert_eq!(edge_out_of_step(&saved, true), Some(24));
}

#[test]
fn a_wrong_panel_choice_number_or_rim_is_a_bad_request() {
    let saved = WindowsSetting::default();
    for wrong in [
        json!({"panel_glass": "milky"}),
        json!({"panel_ground": 9}),
        json!({"panel_ground": 101}),
        json!({"panel_darken": 61}),
        json!({"panel_bend": 101}),
        json!({"panel_bend": 5.5}),
        json!({"panel_rim": "on"}),
    ] {
        assert_eq!(
            entries(&wrong, &saved, &windows(Look::in_effect(&saved), true))
                .unwrap_err()
                .code,
            "bad_request",
            "{wrong}"
        );
    }
}
