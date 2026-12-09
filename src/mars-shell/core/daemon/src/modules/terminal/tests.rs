use super::*;

fn offered() -> Offered {
    Offered::parsed(json!({
        "default": "robbyrussell",
        "columns": 68,
        "prompts": [
            {"id": "robbyrussell", "lines": []},
            {"id": "agnoster", "lines": [[["x", 1, null, "b"]]]},
        ],
    }))
    .unwrap()
}

#[test]
fn the_listed_ids_and_default_come_from_the_file_kept_whole() {
    let offered = offered();
    assert_eq!(offered.ids, ["robbyrussell", "agnoster"]);
    assert_eq!(offered.default, "robbyrussell");
    assert_eq!(offered.whole["columns"], 68);
    assert!(offered.offers("agnoster"));
    assert!(!offered.offers("af-magic"));
}

#[test]
fn an_unset_or_unlisted_pick_means_the_default() {
    let offered = offered();
    assert_eq!(offered.in_effect(Some("agnoster")), "agnoster");
    assert_eq!(offered.in_effect(None), "robbyrussell");
    assert_eq!(offered.in_effect(Some("dropped")), "robbyrussell");
}

#[test]
fn a_file_without_a_default_or_ids_is_refused() {
    assert!(Offered::parsed(json!({"prompts": [{"id": "a"}]})).is_err());
    assert!(Offered::parsed(json!({"default": "a", "prompts": [{"lines": []}]})).is_err());
}

fn texts(runs: &[Value]) -> Vec<&str> {
    runs.iter().map(run_text).collect()
}

#[test]
fn the_recorded_names_become_this_machines() {
    let names = Names::from_raw("bob", "desk");
    let whole = names.swapped_into(json!({
            "prompts": [{"id": "ys", "lines": [[["alice", 1], ["@"], ["laptop", 2], [" ~/please-work"]]]}],
        }));
    assert_eq!(
        texts(whole["prompts"][0]["lines"][0].as_array().unwrap()),
        ["bob", "@", "desk", " ~/please-work"]
    );
}

#[test]
fn the_gap_before_a_right_hand_part_keeps_it_in_place() {
    let names = Names::from_raw("bartholomew", "laptop");
    let mut longer = vec![json!(["alice"]), json!(["          "]), json!(["12:00"])];
    names.swap_in_line(&mut longer);
    assert_eq!(texts(&longer), ["bartholomew", "    ", "12:00"]);
    let mut trailing = vec![json!(["alice"]), json!(["   "])];
    names.swap_in_line(&mut trailing);
    assert_eq!(texts(&trailing), ["bartholomew", "   "]);
}

#[test]
fn a_long_name_is_cut_and_a_missing_one_keeps_the_recorded() {
    let names = Names::from_raw("a-very-long-user-name", "");
    assert_eq!(names.user, "a-very-long-use\u{2026}");
    assert_eq!(names.host, "laptop");
}

#[test]
fn a_pick_needs_an_id() {
    assert_eq!(picked_id(&json!({"id": "agnoster"})).unwrap(), "agnoster");
    assert_eq!(picked_id(&json!({})).unwrap_err().code, "bad_request");
    assert_eq!(
        picked_id(&json!({"id": 3})).unwrap_err().code,
        "bad_request"
    );
}
