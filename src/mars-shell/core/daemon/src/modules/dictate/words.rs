use std::io;
use std::path::Path;

use serde_json::{Value, json};

use super::store::{COMMENT_MARK, Pair, Table};
use crate::util::py;

const WORDS_HEADER: [&str; 2] = [
    "# mars-dictate: what's heard <TAB> what's meant. Learned from your fixes, or",
    "# added with `mars-dictate words add HEARD MEANT`. Edit freely.",
];

pub(super) const FILE_NAME: &str = "words.tsv";

fn lowercase_key(heard: &str) -> String {
    py::strip(heard).to_lowercase()
}

pub(super) fn key_without_comment_mark(heard: &str) -> String {
    let unmarked = heard.trim_start_matches(|c: char| c == COMMENT_MARK || c.is_whitespace());
    lowercase_key(unmarked)
}

pub(super) fn rows(dir: &Path) -> Vec<Value> {
    let Ok(table) = Table::read(&dir.join(FILE_NAME)) else {
        return Vec::new();
    };
    let mut words: Vec<Pair> = Vec::new();
    for pair in table.pairs {
        let heard = pair.key.to_lowercase();
        let meant = py::strip(&pair.value).to_string();
        if meant.is_empty() {
            continue;
        }
        match words.iter_mut().find(|word| word.key == heard) {
            Some(word) => word.value = meant,
            None => words.push(Pair {
                key: heard,
                value: meant,
            }),
        }
    }
    words.sort_by_key(|word| word.value.to_lowercase());
    words
        .into_iter()
        .map(|word| json!({"id": word.key, "meant": word.value}))
        .collect()
}

pub(super) fn add(dir: &Path, heard: &str, meant: &str) -> io::Result<()> {
    let path = dir.join(FILE_NAME);
    let mut table = Table::read(&path)?;
    table.set(&key_without_comment_mark(heard), py::strip(meant));
    table.save(&path, &WORDS_HEADER)
}

pub(super) fn forget(dir: &Path, heard: &str) -> io::Result<bool> {
    let path = dir.join(FILE_NAME);
    let mut table = Table::read(&path)?;
    let key = lowercase_key(heard);
    let before = table.pairs.len();
    table.pairs.retain(|pair| pair.key.to_lowercase() != key);
    if table.pairs.len() == before {
        return Ok(false);
    }
    table.save(&path, &WORDS_HEADER)?;
    Ok(true)
}
