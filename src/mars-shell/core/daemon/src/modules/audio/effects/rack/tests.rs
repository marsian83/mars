use super::edit::{as_value, checked};
use super::stages::{bell, on, starting_stage};
use super::*;
use serde_json::json;

#[test]
fn presets_survive_the_edit_check() {
    for preset in Preset::ALL {
        let rack = preset.rack();
        assert_eq!(checked(as_value(&rack)).unwrap(), rack, "{preset}");
    }
}

#[test]
fn a_set_value_is_clamped_to_its_range() {
    let rack = Preset::Warm.rack();
    let edited = set(&rack, "/3/threshold", json!(-90)).unwrap();
    let Effect::Compressor(dynamics) = &edited[3].effect else {
        panic!("stage 3 of Warm is the compressor");
    };
    assert!((dynamics.threshold - -60.0).abs() < f64::EPSILON);
}

#[test]
fn an_inserted_stage_starts_from_its_kind() {
    let rack = insert(&[], "/-", json!({"kind": "limiter", "ceiling": -3})).unwrap();
    assert_eq!(
        rack,
        vec![on(Effect::Limiter {
            input: 0.0,
            ceiling: -3.0,
            release: 30.0
        })]
    );
    assert!(matches!(
        insert(&[], "/0", json!({"kind": "flanger"})),
        Err(EditError::UnknownKind(_))
    ));
}

#[test]
fn bands_insert_and_remove_by_path() {
    let rack = Preset::Warm.rack();
    let added = insert(&rack, "/2/bands/-", json!(bell(3000.0, 2.0, 1.0))).unwrap();
    let Effect::Equalizer { bands, .. } = &added[2].effect else {
        panic!("stage 2 of Warm is the equalizer");
    };
    assert_eq!(bands.len(), 7);
    let removed = remove(&added, "/2/bands/6").unwrap();
    assert_eq!(removed, rack);
    assert!(remove(&rack, "/2/bands/9").is_err());
}

#[test]
fn crossovers_stay_apart_and_in_order() {
    let rack = Preset::Warm.rack();
    let edited = set(&rack, "/4/low_until", json!(1000)).unwrap();
    let Effect::Multiband { high_from, .. } = edited[4].effect else {
        panic!("stage 4 of Warm is the multiband");
    };
    assert!((high_from - 1250.0).abs() < 1e-9);
}

#[test]
fn a_stage_set_to_its_kind_starts_over() {
    let rack = Preset::Warm.rack();
    let reset = set(&rack, "/5", json!({"kind": "limiter"})).unwrap();
    assert_eq!(
        reset[5],
        serde_json::from_value(starting_stage("limiter").unwrap()).unwrap()
    );
}

#[test]
fn a_wrong_type_is_refused() {
    let rack = Preset::Warm.rack();
    assert!(set(&rack, "/0/side", json!("loud")).is_err());
    assert!(set(&rack, "/0/on", json!(false)).is_ok());
}
