use super::*;

fn listed(slots: &[&str]) -> Vec<String> {
    slots.iter().map(|slot| (*slot).to_string()).collect()
}

fn names(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(slot, name)| ((*slot).to_string(), (*name).to_string()))
        .collect()
}

#[test]
fn prints_come_in_fprintds_slot_order_whatever_order_it_lists_them() {
    let prints = Prints::new(
        &listed(&["right-thumb", "left-index-finger", "a-toe"]),
        BTreeMap::new(),
    );
    let slots: Vec<&str> = prints.slots().iter().map(|slot| slot.name()).collect();
    assert_eq!(slots, vec!["left-index-finger", "right-thumb"]);
}

#[test]
fn the_default_name_is_the_smallest_number_no_other_print_shows() {
    let prints = Prints::new(&listed(&["left-middle-finger"]), BTreeMap::new());
    assert_eq!(
        prints.to_json(),
        json!([{"slot": "left-middle-finger", "name": "Fingerprint 1", "named": false}])
    );
    let right_little = Slot::named("right-little-finger").unwrap();
    assert_eq!(prints.default_name(right_little), "Fingerprint 2");
    let gap = Prints::new(
        &listed(&["left-thumb", "left-index-finger", "left-middle-finger"]),
        names(&[
            ("left-thumb", "Fingerprint 1"),
            ("left-index-finger", "fingerprint 2"),
            ("left-middle-finger", "Office"),
        ]),
    );
    let ring = Slot::named("left-ring-finger").unwrap();
    assert_eq!(gap.default_name(ring), "Fingerprint 3");
}

#[test]
fn unnamed_prints_take_free_numbers_in_slot_order() {
    let prints = Prints::new(
        &listed(&["left-little-finger", "left-index-finger", "left-thumb"]),
        names(&[
            ("left-thumb", "fingerprint 2"),
            ("left-ring-finger", "Fingerprint 1"),
        ]),
    );
    let index = Slot::named("left-index-finger").unwrap();
    let little = Slot::named("left-little-finger").unwrap();
    assert_eq!(prints.shown_name(index), "Fingerprint 1");
    assert_eq!(prints.shown_name(little), "Fingerprint 3");
    let thumb = Slot::named("left-thumb").unwrap();
    let unnamed_thumb = prints.with_name(thumb, None);
    assert_eq!(unnamed_thumb.shown_name(thumb), "Fingerprint 1");
    assert_eq!(unnamed_thumb.shown_name(index), "Fingerprint 2");
    assert_eq!(unnamed_thumb.shown_name(little), "Fingerprint 3");
    assert_eq!(
        unnamed_thumb.to_json(),
        Prints::new(
            &listed(&["left-thumb", "left-little-finger", "left-index-finger"]),
            BTreeMap::new()
        )
        .to_json()
    );
}

#[test]
fn adding_takes_the_first_free_slot() {
    let prints = Prints::new(
        &listed(&["left-thumb", "left-middle-finger"]),
        BTreeMap::new(),
    );
    assert_eq!(prints.first_free(), Slot::named("left-index-finger"));
    let every: Vec<String> = SLOTS.iter().map(|slot| (*slot).to_string()).collect();
    let full = Prints::new(&every, BTreeMap::new());
    assert_eq!(full.len(), MOST);
    assert_eq!(full.first_free(), None);
}

#[test]
fn a_name_is_trimmed_and_an_empty_one_drops_the_stored_name() {
    let prints = Prints::new(&listed(&["left-thumb"]), BTreeMap::new());
    let thumb = Slot::named("left-thumb").unwrap();
    assert_eq!(
        prints.checked_name(thumb, "  Work  ").unwrap(),
        Some("Work".to_string())
    );
    assert_eq!(prints.checked_name(thumb, "   ").unwrap(), None);
}

#[test]
fn a_name_with_control_or_text_direction_characters_is_refused() {
    let prints = Prints::new(&listed(&["left-thumb"]), BTreeMap::new());
    let thumb = Slot::named("left-thumb").unwrap();
    for typed in [
        "Desk\nHome",
        "Desk\u{7}",
        "Desk\u{9b}",
        "\u{202e}kseD",
        "Desk\u{202a}",
        "\u{2066}Desk\u{2069}",
        "Desk\u{2068}",
    ] {
        let refused = prints.checked_name(thumb, typed).unwrap_err();
        assert_eq!(refused.code, "bad_request", "{typed:?}");
        assert_eq!(refused.msg, UNSHOWABLE, "{typed:?}");
    }
    assert!(prints.checked_name(thumb, "Desk \u{2014} Home").is_ok());
    assert!(prints.checked_name(thumb, "\u{5d1}\u{5d9}\u{5ea}").is_ok());
}

#[test]
fn a_name_past_forty_characters_is_refused() {
    let prints = Prints::new(&listed(&["left-thumb"]), BTreeMap::new());
    let thumb = Slot::named("left-thumb").unwrap();
    assert!(prints.checked_name(thumb, &"é".repeat(40)).is_ok());
    let refused = prints.checked_name(thumb, &"é".repeat(41)).unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_eq!(refused.msg, TOO_LONG);
}

#[test]
fn another_prints_shown_name_in_any_case_is_taken() {
    let prints = Prints::new(
        &listed(&["left-thumb", "left-index-finger"]),
        names(&[("left-thumb", "Right Thumb")]),
    );
    let index = Slot::named("left-index-finger").unwrap();
    let thumb = Slot::named("left-thumb").unwrap();
    assert_eq!(
        prints.checked_name(index, "right thumb").unwrap_err().code,
        "exists"
    );
    assert_eq!(
        prints.checked_name(thumb, "fingerprint 1").unwrap_err().msg,
        TAKEN
    );
    assert!(prints.checked_name(thumb, "RIGHT THUMB").is_ok());
}

#[test]
fn naming_a_slot_with_no_print_is_not_found() {
    let prints = Prints::new(&listed(&["left-thumb"]), BTreeMap::new());
    let ring = Slot::named("left-ring-finger").unwrap();
    assert_eq!(
        prints.checked_name(ring, "Ring").unwrap_err().code,
        "not_found"
    );
}

#[test]
fn suggestions_leave_out_names_in_use_in_any_case() {
    let prints = Prints::new(
        &listed(&["left-thumb", "right-thumb"]),
        names(&[("left-thumb", "right THUMB"), ("right-thumb", "Mine")]),
    );
    let suggestions = prints.suggestions();
    assert!(!suggestions.contains(&"Right thumb"));
    assert_eq!(suggestions.first(), Some(&"Right index"));
    assert_eq!(suggestions.len(), 9);
}

#[test]
fn a_stored_name_for_a_slot_fprintd_doesnt_list_is_dropped_at_the_next_write() {
    let prints = Prints::new(
        &listed(&["left-thumb"]),
        names(&[("left-thumb", "Work"), ("right-thumb", "Gone")]),
    );
    assert_eq!(
        prints.stored_names(),
        vec![("left-thumb".to_string(), "Work".to_string())]
    );
    let thumb = Slot::named("left-thumb").unwrap();
    assert!(prints.without(&[thumb]).stored_names().is_empty());
    let enrolled_again = prints.without(&[thumb]).with_enrolled(thumb);
    assert_eq!(enrolled_again.shown_name(thumb), "Fingerprint 1");
    let renamed = prints.with_name(thumb, None);
    assert!(renamed.stored_names().is_empty());
}
