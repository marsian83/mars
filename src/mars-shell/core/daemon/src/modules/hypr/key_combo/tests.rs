use serde_json::json;

use super::*;

fn combo(modmask: i64, key: &str, keycode: i64) -> KeyCombo {
    KeyCombo::of(&json!({"modmask": modmask, "key": key, "keycode": keycode}))
        .expect("a key binding")
}

#[test]
fn digit_row_named_by_position() {
    let one = combo(65, "", 10);
    assert_eq!(one.config, "SUPER+SHIFT+code:10");
    assert_eq!(one.shown(), "Super+Shift+1");
    assert_eq!(combo(64, "", 19).key, "0");
    assert_eq!(combo(64, "", 18).key, "9");
}

#[test]
fn number_pad_keys_say_that_they_are_the_pad_s() {
    assert_eq!(combo(68, "", 86).shown(), "Super+Ctrl+Num +");
    assert_eq!(combo(68, "", 82).key, "Num -");
    assert_eq!(combo(68, "", 90).key, "Num 0");
}

#[test]
fn a_labelled_key_hides_the_modifiers_it_sends() {
    let window = combo(73, "", 201);
    assert_eq!(window.config, "SUPER+ALT+SHIFT+code:201");
    assert_eq!(window.shown(), "Alt+Copilot");
    assert_eq!(combo(65, "", 201).shown(), "Copilot");
    assert_eq!(combo(68, "XF86TouchpadToggle", 0).shown(), "Touchpad");
    assert_eq!(combo(68, "F24", 0).shown(), "Touchpad");
}

#[test]
fn unnamed_labelled_keys_split_into_words() {
    assert_eq!(combo(0, "XF86AudioRecord", 0).key, "Audio Record");
}

#[test]
fn a_config_name_gives_the_caps_its_live_bind_gives() {
    let pairs = [
        ("SUPER+SHIFT+code:10", combo(65, "", 10)),
        ("SUPER+SHIFT+code:201", combo(65, "", 201)),
        ("SUPER+ALT+SHIFT+code:201", combo(73, "", 201)),
        (
            "SUPER+CTRL+xf86touchpadtoggle",
            combo(68, "XF86TouchpadToggle", 0),
        ),
        ("SUPER+q", combo(64, "Q", 0)),
        ("SUPER+CTRL+print", combo(68, "PRINT", 0)),
        ("xf86audioplay", combo(0, "XF86AudioPlay", 0)),
        ("xf86touchpadoff", combo(0, "XF86TouchpadOff", 0)),
        ("SUPER+mouse:272", combo(64, "mouse:272", 0)),
    ];
    for (config, live) in pairs {
        assert_eq!(KeyCombo::from_config(config), Some(live), "{config}");
    }
}

#[test]
fn a_config_name_is_put_in_canonical_order() {
    let combo = KeyCombo::from_config("CTRL+SUPER+Q").expect("a combo");
    assert_eq!(combo.config, "SUPER+CTRL+q");
    assert_eq!(combo.shown(), "Super+Ctrl+Q");
    assert_eq!(
        KeyCombo::from_config("xf86audioplay").map(|c| c.shown()),
        Some("Play".into())
    );
    assert_eq!(
        KeyCombo::from_config("SUPER+code:19").map(|c| c.key),
        Some("0".into())
    );
}

#[test]
fn a_config_name_without_a_key_is_none() {
    for config in [
        "",
        "SUPER+",
        "HYPER+q",
        "SUPER+gesture:3:up",
        "switch:on:Lid",
    ] {
        assert!(KeyCombo::from_config(config).is_none(), "{config}");
    }
}

#[test]
fn a_combo_reads_its_modifiers_in_any_order_and_writes_them_in_one() {
    let combo = Combo::parsed("shift+SUPER+code:10").expect("a combo");
    assert_eq!(
        combo.modifiers,
        Modifiers::of(&[Modifier::Super, Modifier::Shift])
    );
    assert_eq!(combo.key, "code:10");
    assert_eq!(combo.to_string(), "SUPER+SHIFT+code:10");
    assert_eq!(
        Combo::parsed("print").map(|c| c.to_string()),
        Some("print".into())
    );
    assert!(Combo::parsed("HYPER+q").is_none());
    assert!(Combo::parsed("SUPER+").is_none());
    assert_eq!(
        "CTRL+ALT".parse::<Modifiers>().unwrap().caps(),
        vec!["Ctrl", "Alt"]
    );
}

#[test]
fn releases_and_switches_are_not_keys() {
    assert!(KeyCombo::of(&json!({"key": "F24", "release": true})).is_none());
    assert!(KeyCombo::of(&json!({"key": "switch:on:Lid Switch"})).is_none());
}
