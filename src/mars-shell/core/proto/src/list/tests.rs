use super::*;
use serde_json::json;

fn rows(ids: &[&str]) -> Vec<Value> {
    ids.iter().map(|id| json!({"id": id, "v": 0})).collect()
}

fn check(old: &[Value], new: &[Value]) -> Vec<ListOp> {
    let ops = diff(old, new);
    let mut copy = old.to_vec();
    apply(&mut copy, &ops).unwrap_or_else(|e| panic!("{e}: {ops:?}"));
    assert_eq!(copy, new, "ops {ops:?}");
    ops
}

#[test]
fn one_row_to_the_bottom_is_one_move() {
    let ops = check(
        &rows(&["a", "b", "c", "d", "e"]),
        &rows(&["b", "c", "d", "e", "a"]),
    );
    assert_eq!(ops, vec![ListOp::Move { from: 0, to: 4 }]);
}

#[test]
fn a_new_row_on_top_is_one_insert() {
    let ops = check(&rows(&["a", "b"]), &rows(&["n", "a", "b"]));
    assert_eq!(
        ops,
        vec![ListOp::Insert {
            at: 0,
            rows: rows(&["n"])
        }]
    );
}

#[test]
fn a_changed_row_is_an_update_with_a_patch() {
    let old = rows(&["a", "b"]);
    let mut new = old.clone();
    new[1]["v"] = json!(5);
    let ops = check(&old, &new);
    assert_eq!(
        ops,
        vec![ListOp::Update {
            at: 1,
            id: "b".into(),
            set: json!({"v":5})
        }]
    );
}

#[test]
fn a_row_keeps_its_place_by_list_id_while_its_id_changes() {
    let old = vec![json!({"id": "a"}), json!({"id": "sending-1"})];
    let new = vec![
        json!({"id": "a"}),
        json!({"id": "m9", "list_id": "sending-1"}),
    ];
    let ops = check(&old, &new);
    assert_eq!(
        ops,
        vec![ListOp::Update {
            at: 1,
            id: "sending-1".into(),
            set: json!({"id": "m9", "list_id": "sending-1"})
        }]
    );
}

#[test]
fn runs_of_removals_merge() {
    let ops = check(&rows(&["a", "b", "c", "d", "e"]), &rows(&["a", "e"]));
    assert_eq!(ops, vec![ListOp::Remove { at: 1, n: 3 }]);
}

#[test]
fn emptying_the_list_is_a_remove() {
    let ops = check(&rows(&["a", "b"]), &[]);
    assert_eq!(ops, vec![ListOp::Remove { at: 0, n: 2 }]);
}

#[test]
fn duplicate_ids_fall_back_to_reset() {
    let ops = check(&rows(&["a"]), &rows(&["b", "b"]));
    assert!(matches!(ops.as_slice(), [ListOp::Reset { .. }]));
}

#[test]
fn fuzzed_edits_always_reproduce_the_new_list() {
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut rnd = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bound = u64::try_from(bound.max(1)).unwrap();
        usize::try_from(state % bound).unwrap()
    };
    let mut next_id = 0_u64;
    let mut list: Vec<Value> = Vec::new();
    for _ in 0..20_000 {
        let mut new = list.clone();
        for _ in 0..=rnd(6) {
            match rnd(5) {
                0 => {
                    next_id += 1;
                    let at = rnd(new.len() + 1);
                    new.insert(at, json!({"id": next_id.to_string(), "v": rnd(3)}));
                }
                1 if !new.is_empty() => {
                    new.remove(rnd(new.len()));
                }
                2 if !new.is_empty() => {
                    let at = rnd(new.len());
                    new[at]["v"] = json!(rnd(3));
                    if rnd(4) == 0 {
                        new[at]["extra"] = json!({"x": rnd(2)});
                    }
                }
                3 if new.len() > 1 => {
                    let row = new.remove(rnd(new.len()));
                    new.insert(rnd(new.len() + 1), row);
                }
                _ if new.len() > 12 => new.truncate(rnd(12)),
                _ => {}
            }
        }
        check(&list, &new);
        list = new;
    }
}

#[test]
fn long_shuffled_lists_reproduce_with_the_fewest_moves() {
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut rnd = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % u64::try_from(bound.max(1)).unwrap()).unwrap()
    };
    for round in 0..300 {
        let len = 50 + rnd(400);
        let old: Vec<Value> = (0..len).map(|n| json!({"id": n.to_string()})).collect();
        let mut new = old.clone();
        for _ in 0..rnd(len / 4 + 1) {
            let row = new.remove(rnd(new.len()));
            new.insert(rnd(new.len() + 1), row);
        }
        for fresh in 0..rnd(len / 8 + 1) {
            let at = rnd(new.len() + 1);
            new.insert(at, json!({"id": format!("new{round}-{fresh}")}));
        }
        let ops = check(&old, &new);
        if matches!(ops.as_slice(), [ListOp::Reset { .. }]) {
            continue;
        }
        let old_places: Vec<usize> = new
            .iter()
            .filter_map(|row| old.iter().position(|kept| kept == row))
            .collect();
        let staying = longest_increasing_members(&old_places)
            .into_iter()
            .filter(|stays| *stays)
            .count();
        let moves = ops
            .iter()
            .filter(|op| matches!(op, ListOp::Move { .. }))
            .count();
        assert_eq!(moves, old_places.len() - staying, "ops {ops:?}");
    }
}
