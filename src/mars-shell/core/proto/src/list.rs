use std::collections::HashMap;
use std::collections::HashSet;

use serde_json::Value;
use thiserror::Error;

use crate::msg::ListOp;
use crate::patch;
use crate::places::Places;

#[must_use]
pub fn id_of(row: &Value) -> Option<&str> {
    row.get("list_id")
        .or_else(|| row.get("id"))
        .and_then(Value::as_str)
}

#[must_use]
pub fn diff(old: &[Value], new: &[Value]) -> Vec<ListOp> {
    if old == new {
        return Vec::new();
    }
    let (Some(old_ids), Some(new_ids)) = (unique_ids(old), unique_ids(new)) else {
        return reset_to(new);
    };
    let new_index = index_by_id(&new_ids);
    let old_index = index_by_id(&old_ids);
    let mut ops = removals(&old_ids, &new_index);
    let kept: Vec<&str> = old_ids
        .iter()
        .copied()
        .filter(|id| new_index.contains_key(id))
        .collect();
    if kept.is_empty() && !old.is_empty() && !new.is_empty() {
        return reset_to(new);
    }
    ops.extend(moves_and_inserts(&kept, new, &new_ids, &old_index));
    ops.extend(updates(old, new, &new_ids, &old_index));
    if !new.is_empty() && ops.len() > new.len() {
        return reset_to(new);
    }
    ops
}

fn reset_to(new: &[Value]) -> Vec<ListOp> {
    vec![ListOp::Reset { rows: new.to_vec() }]
}

fn index_by_id<'row>(ids: &[&'row str]) -> HashMap<&'row str, usize> {
    ids.iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect()
}

fn removals(old_ids: &[&str], new_index: &HashMap<&str, usize>) -> Vec<ListOp> {
    let mut ops = Vec::new();
    let mut index = old_ids.len();
    while index > 0 {
        index -= 1;
        if new_index.contains_key(old_ids[index]) {
            continue;
        }
        let last_removed = index;
        while index > 0 && !new_index.contains_key(old_ids[index - 1]) {
            index -= 1;
        }
        ops.push(ListOp::Remove {
            at: index,
            n: last_removed - index + 1,
        });
    }
    ops
}

fn moves_and_inserts(
    kept: &[&str],
    new: &[Value],
    new_ids: &[&str],
    old_index: &HashMap<&str, usize>,
) -> Vec<ListOp> {
    let stable = rows_that_stay(kept, new_ids);
    let slots = Slots::new(kept, new_ids, &stable);
    let mut places = Places::new(slots.len);
    for &slot in slots.kept.values() {
        places.fill(slot);
    }
    let mut ops = Vec::new();
    let mut index = new_ids.len();
    while index > 0 {
        index -= 1;
        let id = new_ids[index];
        if stable.contains(id) {
            continue;
        }
        if let Some(&was) = slots.kept.get(id) {
            let from = places.filled_before(was);
            places.empty(was);
            let to = places.filled_before(slots.placed[index]);
            places.fill(slots.placed[index]);
            ops.push(ListOp::Move { from, to });
            continue;
        }
        let last_inserted = index;
        while index > 0 && !old_index.contains_key(new_ids[index - 1]) {
            index -= 1;
        }
        let at = places.filled_before(slots.placed[last_inserted]);
        for &slot in &slots.placed[index..=last_inserted] {
            places.fill(slot);
        }
        ops.push(ListOp::Insert {
            at,
            rows: new[index..=last_inserted].to_vec(),
        });
    }
    ops
}

fn rows_that_stay<'row>(current: &[&'row str], new_ids: &[&str]) -> HashSet<&'row str> {
    let new_index = index_by_id(new_ids);
    let new_positions: Vec<usize> = current.iter().map(|id| new_index[id]).collect();
    current
        .iter()
        .zip(longest_increasing_members(&new_positions))
        .filter(|(_, on_longest_run)| *on_longest_run)
        .map(|(id, _)| *id)
        .collect()
}

struct Slots<'row> {
    kept: HashMap<&'row str, usize>,
    placed: Vec<usize>,
    len: usize,
}

impl<'row> Slots<'row> {
    fn new(kept: &[&'row str], new_ids: &[&'row str], stable: &HashSet<&str>) -> Slots<'row> {
        let new_index = index_by_id(new_ids);
        let kept_position = index_by_id(kept);
        let mut keys: Vec<(usize, usize, Option<&'row str>)> = kept
            .iter()
            .enumerate()
            .map(|(position, id)| (position, new_index[id], Some(*id)))
            .collect();
        let mut next_stable_position = kept.len();
        for (index, id) in new_ids.iter().enumerate().rev() {
            if stable.contains(id) {
                next_stable_position = kept_position[id];
            } else {
                keys.push((next_stable_position, index, None));
            }
        }
        keys.sort_unstable_by_key(|&(position, index, _)| (position, index));
        let mut slots = Slots {
            kept: HashMap::with_capacity(kept.len()),
            placed: vec![0; new_ids.len()],
            len: keys.len(),
        };
        for (slot, (_, index, kept_id)) in keys.into_iter().enumerate() {
            match kept_id {
                Some(id) => {
                    slots.kept.insert(id, slot);
                }
                None => slots.placed[index] = slot,
            }
        }
        slots
    }
}

fn updates(
    old: &[Value],
    new: &[Value],
    new_ids: &[&str],
    old_index: &HashMap<&str, usize>,
) -> Vec<ListOp> {
    let mut ops = Vec::new();
    for (at, row) in new.iter().enumerate() {
        let id = new_ids[at];
        let Some(&was) = old_index.get(id) else {
            continue;
        };
        if let Some(set) = patch::diff(&old[was], row) {
            ops.push(ListOp::Update {
                at,
                id: id.to_string(),
                set,
            });
        }
    }
    ops
}

#[derive(Debug, Error)]
pub enum ListError {
    #[error("insert at {at} past the end ({len})")]
    InsertPastEnd { at: usize, len: usize },
    #[error("remove {n} at {at} past the end ({len})")]
    RemovePastEnd { n: usize, at: usize, len: usize },
    #[error("update at {at} past the end")]
    UpdatePastEnd { at: usize },
    #[error("update at {at}: id {id} isn't the row there")]
    UpdateWrongRow { at: usize, id: String },
    #[error("move {from} -> {to} out of range ({len})")]
    MoveOutOfRange { from: usize, to: usize, len: usize },
}

pub fn apply(list: &mut Vec<Value>, ops: &[ListOp]) -> Result<(), ListError> {
    for op in ops {
        match op {
            ListOp::Insert { at, rows } => {
                if *at > list.len() {
                    return Err(ListError::InsertPastEnd {
                        at: *at,
                        len: list.len(),
                    });
                }
                list.splice(*at..*at, rows.iter().cloned());
            }
            ListOp::Remove { at, n } => {
                if at + n > list.len() {
                    return Err(ListError::RemovePastEnd {
                        n: *n,
                        at: *at,
                        len: list.len(),
                    });
                }
                list.drain(*at..at + n);
            }
            ListOp::Update { at, id, set } => {
                let row = list
                    .get_mut(*at)
                    .ok_or(ListError::UpdatePastEnd { at: *at })?;
                if id_of(row) != Some(id.as_str()) {
                    return Err(ListError::UpdateWrongRow {
                        at: *at,
                        id: id.clone(),
                    });
                }
                patch::apply(row, set);
            }
            ListOp::Move { from, to } => {
                if *from >= list.len() || *to >= list.len() {
                    return Err(ListError::MoveOutOfRange {
                        from: *from,
                        to: *to,
                        len: list.len(),
                    });
                }
                let row = list.remove(*from);
                list.insert(*to, row);
            }
            ListOp::Reset { rows } => list.clone_from(rows),
        }
    }
    Ok(())
}

fn unique_ids(rows: &[Value]) -> Option<Vec<&str>> {
    let ids: Option<Vec<&str>> = rows.iter().map(id_of).collect();
    let ids = ids?;
    let mut seen = HashSet::with_capacity(ids.len());
    ids.iter().all(|id| seen.insert(*id)).then_some(ids)
}

fn longest_increasing_members(values: &[usize]) -> Vec<bool> {
    let mut smallest_tail_by_length: Vec<usize> = Vec::new();
    let mut predecessor: Vec<Option<usize>> = vec![None; values.len()];
    for (index, &value) in values.iter().enumerate() {
        let length = smallest_tail_by_length.partition_point(|&tail| values[tail] < value);
        if length > 0 {
            predecessor[index] = Some(smallest_tail_by_length[length - 1]);
        }
        if length == smallest_tail_by_length.len() {
            smallest_tail_by_length.push(index);
        } else {
            smallest_tail_by_length[length] = index;
        }
    }
    let mut members = vec![false; values.len()];
    let mut member = smallest_tail_by_length.last().copied();
    while let Some(index) = member {
        members[index] = true;
        member = predecessor[index];
    }
    members
}

#[cfg(test)]
mod tests;
