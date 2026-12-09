
use super::*;

const DEFAULT_FILE: &str =
    "# Written by mars-core from settings.toml [nightlight] (Settings > Arrangement).
schedule=custom
from=21:00
to=07:00
warmth=3400
";

#[test]
fn nothing_saved_is_custom_from_nine_to_seven_at_3400() {
    let setting = NightSetting::default();
    assert_eq!(setting.conf_text(), DEFAULT_FILE);
    assert_eq!(
        setting.published(),
        json!({"schedule": "custom", "from": "21:00", "to": "07:00", "warmth": 3400,
                   "warmth_min": 2700, "warmth_max": 5000})
    );
}

#[test]
fn saved_values_that_dont_read_fall_back_one_by_one() {
    let setting = NightSetting::in_effect(&NightlightSetting {
        schedule: Some("sunset".into()),
        from: Some("9pm".into()),
        to: Some("06:30".into()),
        warmth: Some(99_999),
        latitude: Some(59.92),
        longitude: None,
    });
    assert_eq!(
        setting.published(),
        json!({"schedule": "sunset", "from": "21:00", "to": "06:30", "warmth": 3400,
                   "warmth_min": 2700, "warmth_max": 5000})
    );
    assert!(!setting.conf_text().contains("latitude"), "both or neither");
}

#[test]
fn a_saved_place_is_passed_on() {
    let setting = NightSetting::in_effect(&NightlightSetting {
        latitude: Some(19.07),
        longitude: Some(72.88),
        ..NightlightSetting::default()
    });
    assert!(
        setting
            .conf_text()
            .ends_with("warmth=3400\nlatitude=19.07\nlongitude=72.88\n")
    );
}

#[test]
fn only_the_asked_keys_are_written() {
    let (changed, entries) = NightSetting::default()
        .changed_by(&json!({"schedule": "sunset", "warmth": 2700}))
        .unwrap();
    assert_eq!(
        entries,
        [
            (NIGHTLIGHT_SCHEDULE, Entry::Text("sunset".into())),
            (NIGHTLIGHT_WARMTH, Entry::Integer(2700)),
        ]
    );
    assert_eq!(changed.published()["from"], "21:00");
    let (changed, entries) = NightSetting::default()
        .changed_by(&json!({"from": "22:30", "to": "06:05"}))
        .unwrap();
    assert_eq!(
        entries,
        [
            (NIGHTLIGHT_FROM, Entry::Text("22:30".into())),
            (NIGHTLIGHT_TO, Entry::Text("06:05".into())),
        ]
    );
    assert!(changed.conf_text().contains("from=22:30\nto=06:05\n"));
}

#[test]
fn invalid_values_are_refused() {
    for wrong in [
        json!({}),
        json!(null),
        json!({"schedule": "always"}),
        json!({"schedule": 1}),
        json!({"from": "9:00"}),
        json!({"from": "24:00"}),
        json!({"to": "07:60"}),
        json!({"to": "07:00:00"}),
        json!({"to": "+7:00"}),
        json!({"warmth": 2600}),
        json!({"warmth": 5100}),
        json!({"warmth": 3400.5}),
        json!({"warmth": "3400"}),
        json!({"latitude": 19.07}),
        json!({"schedule": "custom", "colour": "red"}),
        json!({"from": "07:00"}),
        json!({"to": "21:00"}),
        json!({"from": "22:00", "to": "22:00"}),
    ] {
        assert_eq!(
            NightSetting::default().changed_by(&wrong).unwrap_err().code,
            "bad_request",
            "{wrong}"
        );
    }
}

#[test]
fn an_empty_custom_window_is_refused_only_when_asked() {
    let empty = NightSetting::in_effect(&NightlightSetting {
        schedule: Some("off".into()),
        from: Some("22:00".into()),
        to: Some("22:00".into()),
        ..NightlightSetting::default()
    });
    assert!(empty.changed_by(&json!({"warmth": 3000})).is_ok());
    assert!(empty.changed_by(&json!({"schedule": "sunset"})).is_ok());
    assert_eq!(
        empty
            .changed_by(&json!({"schedule": "custom"}))
            .unwrap_err()
            .code,
        "bad_request"
    );
    assert!(empty.changed_by(&json!({"to": "06:00"})).is_ok());
}

#[test]
fn wall_times_read_only_as_two_digit_pairs() {
    assert_eq!("00:00".parse(), Ok(WallTime { hour: 0, minute: 0 }));
    assert_eq!(
        "23:59".parse(),
        Ok(WallTime {
            hour: 23,
            minute: 59
        })
    );
    assert_eq!("7:00".parse::<WallTime>(), Err(()));
    assert_eq!("07-00".parse::<WallTime>(), Err(()));
    assert_eq!(WallTime::MORNING.to_string(), "07:00");
}
