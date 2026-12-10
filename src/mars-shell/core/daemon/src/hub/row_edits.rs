use std::sync::Arc;

use mars_core_proto::{ListOp, list, patch};
use serde_json::Value;

use super::follower::followed;
use super::hub_handle::Hub;
use super::outgoing::list_change;
use super::publishing::send_change;
use super::topic::unknown_topic;

#[derive(Debug)]
pub enum RowEdit {
    Insert { at: usize, row: Value },
    Remove { at: usize },
    Move { from: usize, to: usize },
    Replace { at: usize, row: Value },
}

impl Hub {
    pub fn edit_list(&self, topic: &str, edits: Vec<RowEdit>) {
        if edits.is_empty() {
            return;
        }
        self.unshare_list(topic);
        let mut hub = self.lock();
        let hub = &mut *hub;
        let Some(entry) = hub.topics.get_mut(topic) else {
            return unknown_topic(topic);
        };
        if !entry.published {
            return;
        }
        let Value::Array(rows) = Arc::make_mut(&mut entry.value) else {
            return;
        };
        let ops = edited(rows, edits);
        if ops.is_empty() {
            return;
        }
        entry.seq += 1;
        followed(&hub.followers, topic);
        if !entry.subs.is_empty() {
            let change = list_change(topic, entry.seq, ops, &entry.value);
            send_change(entry, topic, &change, &hub.clients);
        }
    }

    fn unshare_list(&self, topic: &str) {
        let shared = match self.lock().topics.get(topic) {
            Some(entry) if Arc::strong_count(&entry.value) > 1 => Arc::clone(&entry.value),
            _ => return,
        };
        let copy = Arc::new(Value::clone(&shared));
        if let Some(entry) = self.lock().topics.get_mut(topic)
            && Arc::ptr_eq(&entry.value, &shared)
        {
            entry.value = copy;
        }
    }
}

fn edited(rows: &mut Vec<Value>, edits: Vec<RowEdit>) -> Vec<ListOp> {
    let mut ops: Vec<ListOp> = Vec::new();
    for edit in edits {
        match edit {
            RowEdit::Insert { at, mut row } => {
                patch::normalize(&mut row);
                insert(rows, &mut ops, at, row);
            }
            RowEdit::Remove { at } => remove(rows, &mut ops, at),
            RowEdit::Move { from, to } => {
                let row = rows.remove(from);
                rows.insert(to, row);
                ops.push(ListOp::Move { from, to });
            }
            RowEdit::Replace { at, mut row } => {
                patch::normalize(&mut row);
                replace(rows, &mut ops, at, row);
            }
        }
    }
    ops
}

fn insert(rows: &mut Vec<Value>, ops: &mut Vec<ListOp>, at: usize, row: Value) {
    rows.insert(at, row.clone());
    match ops.last_mut() {
        Some(ListOp::Insert { at: start, rows }) if *start + rows.len() == at => rows.push(row),
        _ => ops.push(ListOp::Insert {
            at,
            rows: vec![row],
        }),
    }
}

fn remove(rows: &mut Vec<Value>, ops: &mut Vec<ListOp>, at: usize) {
    rows.remove(at);
    match ops.last_mut() {
        Some(ListOp::Remove { at: start, n }) if *start == at || *start == at + 1 => {
            *start = at;
            *n += 1;
        }
        _ => ops.push(ListOp::Remove { at, n: 1 }),
    }
}

fn replace(rows: &mut Vec<Value>, ops: &mut Vec<ListOp>, at: usize, row: Value) {
    let Some(id) = list::id_of(&row).filter(|id| list::id_of(&rows[at]) == Some(*id)) else {
        remove(rows, ops, at);
        return insert(rows, ops, at, row);
    };
    let Some(set) = patch::diff(&rows[at], &row) else {
        return;
    };
    ops.push(ListOp::Update {
        at,
        id: id.to_string(),
        set,
    });
    rows[at] = row;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rows(ids: &[&str]) -> Vec<Value> {
        ids.iter().map(|id| json!({"id": id, "v": 0})).collect()
    }

    fn check(old: &[&str], edits: Vec<RowEdit>) -> (Vec<Value>, Vec<ListOp>) {
        let mut edited_rows = rows(old);
        let ops = edited(&mut edited_rows, edits);
        let mut replayed = rows(old);
        list::apply(&mut replayed, &ops).unwrap();
        assert_eq!(replayed, edited_rows, "the ops sent replay the edits");
        (edited_rows, ops)
    }

    #[test]
    fn neighbouring_inserts_and_removes_go_out_as_one_op_each() {
        let (after, ops) = check(
            &["a", "b", "c", "d"],
            vec![
                RowEdit::Remove { at: 2 },
                RowEdit::Remove { at: 1 },
                RowEdit::Insert {
                    at: 1,
                    row: json!({"id": "x"}),
                },
                RowEdit::Insert {
                    at: 2,
                    row: json!({"id": "y"}),
                },
            ],
        );
        assert_eq!(
            after,
            vec![
                rows(&["a"])[0].clone(),
                json!({"id": "x"}),
                json!({"id": "y"}),
                rows(&["d"])[0].clone()
            ]
        );
        assert_eq!(ops.len(), 2);
    }

    #[test]
    fn a_replace_sends_only_what_changed_and_nothing_when_nothing_did() {
        let (_, ops) = check(
            &["a", "b"],
            vec![
                RowEdit::Replace {
                    at: 0,
                    row: json!({"id": "a", "v": 0}),
                },
                RowEdit::Move { from: 1, to: 0 },
                RowEdit::Replace {
                    at: 0,
                    row: json!({"id": "b", "v": 1, "gone": null}),
                },
            ],
        );
        assert_eq!(
            ops,
            vec![
                ListOp::Move { from: 1, to: 0 },
                ListOp::Update {
                    at: 0,
                    id: "b".into(),
                    set: json!({"v": 1})
                }
            ]
        );
    }

    #[test]
    fn random_edits_replay_from_the_ops_sent() {
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut below = move |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % u64::try_from(bound.max(1)).unwrap()).unwrap()
        };
        let mut next_id = 0;
        let mut length = 0;
        let mut ids = Vec::new();
        for _ in 0..5_000 {
            let mut edits = Vec::new();
            for _ in 0..=below(8) {
                next_id += 1;
                let row = json!({"id": next_id.to_string(), "v": below(3)});
                match below(4) {
                    0 if length > 0 => {
                        edits.push(RowEdit::Remove { at: below(length) });
                        length -= 1;
                    }
                    1 if length > 1 => edits.push(RowEdit::Move {
                        from: below(length),
                        to: below(length),
                    }),
                    2 if length > 0 => {
                        let at = below(length);
                        let id = if below(4) == 0 {
                            next_id.to_string()
                        } else {
                            ids.get(at).map_or(String::new(), |row: &Value| {
                                row["id"].as_str().unwrap_or_default().to_string()
                            })
                        };
                        edits.push(RowEdit::Replace {
                            at,
                            row: json!({"id": id, "v": below(3)}),
                        });
                    }
                    _ => {
                        edits.push(RowEdit::Insert {
                            at: below(length + 1),
                            row,
                        });
                        length += 1;
                    }
                }
            }
            let before: Vec<Value> = ids.clone();
            let ops = edited(&mut ids, edits);
            let mut replayed = before;
            list::apply(&mut replayed, &ops).unwrap();
            assert_eq!(replayed, ids);
            if length > 40 {
                ids.truncate(20);
                length = 20;
            }
        }
    }
}
