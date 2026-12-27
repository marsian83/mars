use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::io;
use std::io::Read;
use std::io::Seek;
use std::io::Write;
use std::mem;
use std::path::Path;

use rustix::fs::FlockOperation;
use serde_json::Value;

use super::timers::{self, RINGING};

fn changed_under_lock<T>(file: &Path, change: impl FnOnce(&mut Vec<Value>) -> T) -> io::Result<T> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut list = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)?;
    rustix::fs::flock(&list, FlockOperation::LockExclusive)?;
    let mut entries = read_entries(&mut list)?;
    let changed = change(&mut entries);
    list.set_len(0)?;
    list.rewind()?;
    list.write_all(Value::Array(entries).to_string().as_bytes())?;
    Ok(changed)
}

fn read_entries(list: &mut File) -> io::Result<Vec<Value>> {
    let mut text = String::new();
    list.read_to_string(&mut text)?;
    match serde_json::from_str(&text) {
        Ok(Value::Array(entries)) => Ok(entries),
        _ => Ok(Vec::new()),
    }
}

pub(super) fn add(file: &Path, entry: Value) -> io::Result<()> {
    changed_under_lock(file, |entries| entries.push(entry))
}

pub(super) fn start_ringing(file: &Path, id: &str) -> io::Result<Option<Value>> {
    changed_under_lock(file, |entries| {
        let entry = entries
            .iter_mut()
            .find(|entry| entry["id"] == id && !timers::rings(entry))?;
        entry[RINGING] = Value::Bool(true);
        Some(entry.clone())
    })
}

pub(super) fn take(file: &Path, id: &str) -> io::Result<Option<Value>> {
    changed_under_lock(file, |entries| {
        let (taken, kept): (Vec<Value>, Vec<Value>) = mem::take(entries)
            .into_iter()
            .partition(|entry| entry["id"] == id);
        *entries = kept;
        taken.into_iter().next()
    })
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use serde_json::json;

    use super::*;

    #[test]
    fn a_ringing_entry_rings_once_and_is_kept_until_it_is_taken() {
        let file = env::temp_dir().join(format!("mars-timers-{}.json", process::id()));
        let tea = json!({"id": "a", "due": 5.0, "kind": "timer", "label": "Tea"});
        let egg = json!({"id": "b", "due": 9.0, "kind": "timer", "label": "Egg"});
        for entry in [&tea, &egg] {
            add(&file, entry.clone()).expect("added");
        }
        let rung = start_ringing(&file, "a").expect("read").expect("rings");
        assert_eq!(rung["label"], "Tea");
        assert_eq!(start_ringing(&file, "a").expect("read"), None);
        assert_eq!(start_ringing(&file, "gone").expect("read"), None);
        let ids = |list: Vec<timers::Pending>| -> Vec<String> {
            list.into_iter().map(|pending| pending.id).collect()
        };
        assert_eq!(ids(timers::load(&file)), ["b"]);
        assert_eq!(ids(timers::still_ringing(&file)), ["a"]);
        assert!(take(&file, "a").expect("read").is_some());
        assert!(timers::still_ringing(&file).is_empty());
        fs::remove_file(&file).expect("removed");
    }
}
