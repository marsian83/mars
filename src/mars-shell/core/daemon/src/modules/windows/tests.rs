use super::*;

#[test]
fn a_change_names_switches_or_one_of_the_spacings_or_carries() {
    let asked = entries(&json!({"focus_follows_pointer": false, "spacing": "roomy"})).unwrap();
    assert_eq!(
        asked,
        [
            (FOCUS_FOLLOWS_POINTER, Entry::Flag(false)),
            (SPACING, Entry::Text("roomy".into()))
        ]
    );
    for carry in ["short", "medium", "far"] {
        let asked = entries(&json!({"throw_carry": carry})).unwrap();
        assert_eq!(asked, [(THROW_CARRY, Entry::Text(carry.into()))]);
    }
    assert_eq!(entries(&json!({"shake": false})).unwrap(), []);
    for wrong in [
        json!({"press": "off"}),
        json!({"spacing": "huge"}),
        json!({"spacing": 8}),
        json!({"throw_carry": "farther"}),
        json!({"throw_carry": 0.3}),
    ] {
        assert_eq!(entries(&wrong).unwrap_err().code, "bad_request", "{wrong}");
    }
}

#[test]
fn shake_is_a_switch_of_its_own() {
    assert_eq!(shake_asked(&json!({"shake": true})).unwrap(), Some(true));
    assert_eq!(
        shake_asked(&json!({"shake": false, "press": true})).unwrap(),
        Some(false)
    );
    assert_eq!(shake_asked(&json!({"press": true})).unwrap(), None);
    for wrong in [
        json!({"shake": "on"}),
        json!({"shake": 1}),
        json!({"shake": null}),
    ] {
        assert_eq!(
            shake_asked(&wrong).unwrap_err().code,
            "bad_request",
            "{wrong}"
        );
    }
}

#[test]
fn a_spacing_missing_or_unknown_in_the_file_is_compact_as_the_lua_reads_it() {
    assert_eq!(SPACINGS.in_effect(None), "compact");
    assert_eq!(SPACINGS.in_effect(Some("wide")), "compact");
    assert_eq!(SPACINGS.in_effect(Some("none")), "none");
}

#[test]
fn a_carry_missing_or_unknown_in_the_file_is_medium_as_the_lua_reads_it() {
    assert_eq!(CARRIES.in_effect(None), "medium");
    assert_eq!(CARRIES.in_effect(Some("farther")), "medium");
    assert_eq!(CARRIES.in_effect(Some("short")), "short");
    assert_eq!(CARRIES.in_effect(Some("far")), "far");
}

#[test]
fn a_change_names_a_layout_or_its_options() {
    let asked = entries(&json!({
        "layout": "floating",
        "tiling_new_window": "before",
        "scrolling_focus": "centre",
        "floating_snap": false,
    }))
    .unwrap();
    assert_eq!(
        asked,
        [
            (FLOATING_SNAP, Entry::Flag(false)),
            (LAYOUT, Entry::Text("floating".into())),
            (TILING_NEW_WINDOW, Entry::Text("before".into())),
            (SCROLLING_FOCUS, Entry::Text("centre".into())),
        ]
    );
    for wrong in [
        json!({"layout": "stacking"}),
        json!({"layout": true}),
        json!({"tiling_new_window": "left"}),
        json!({"scrolling_focus": "center"}),
        json!({"floating_snap": "on"}),
    ] {
        assert_eq!(entries(&wrong).unwrap_err().code, "bad_request", "{wrong}");
    }
}
