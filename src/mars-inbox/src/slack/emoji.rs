//! Emoji by Slack's names, both ways: ":smile:" is 😄 (shortcodes.tsv, made from
//! iamcal/emoji-data by shortcodes.py beside it), and a reaction goes to Slack by name. A
//! workspace's own emoji stay ":name:" with their picture, fetched into the cache once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::Value;

const TABLE: &str = include_str!("shortcodes.tsv");
/// The variation selector some emoji carry and the shell's picker may leave out.
const VS16: char = '\u{fe0f}';

struct Names {
    by_name: HashMap<&'static str, &'static str>,
    by_character: HashMap<String, &'static str>,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    let mut by_name = HashMap::new();
    let mut by_character = HashMap::new();
    for line in TABLE.lines().filter(|line| !line.starts_with('#')) {
        let Some((name, character)) = line.split_once('\t') else {
            continue;
        };
        by_name.entry(name).or_insert(character);
        // (the first name of each is the one it's sent as)
        by_character.entry(character.to_string()).or_insert(name);
        by_character
            .entry(character.replace(VS16, ""))
            .or_insert(name);
    }
    Names {
        by_name,
        by_character,
    }
});

/// The character Slack's name stands for: "smile", "+1::skin-tone-3".
pub fn character(name: &str) -> Option<&'static str> {
    NAMES.by_name.get(name).copied()
}

/// Slack's name for a character ("👍" is "+1"), with or without its variation selector.
pub fn name_of(character: &str) -> Option<&'static str> {
    let names = &*NAMES;
    names
        .by_character
        .get(character)
        .or_else(|| names.by_character.get(&character.replace(VS16, "")))
        .copied()
}

/// What a workspace's own emoji name stands for: its picture, or a standard emoji it is
/// another name for.
#[derive(Debug, Clone, PartialEq)]
pub enum Custom {
    Picture(String),
    Standard(&'static str),
}

/// `emoji.list`'s `emoji` (name: address, or "alias:other") with every alias followed.
pub fn resolve(listed: &serde_json::Map<String, Value>) -> HashMap<String, Custom> {
    let mut out = HashMap::new();
    for name in listed.keys() {
        let mut at = name.as_str();
        for _ in 0..5 {
            match listed.get(at).and_then(Value::as_str) {
                Some(value) if value.starts_with("alias:") => {
                    let other = &value["alias:".len()..];
                    if !listed.contains_key(other) {
                        if let Some(standard) = character(other) {
                            out.insert(name.clone(), Custom::Standard(standard));
                        }
                        break;
                    }
                    at = other;
                }
                Some(url) => {
                    out.insert(name.clone(), Custom::Picture(url.to_string()));
                    break;
                }
                None => break,
            }
        }
    }
    out
}

/// Where a workspace emoji's picture is kept: named after it and its address's ending.
pub fn file(dir: &Path, name: &str, url: &str) -> PathBuf {
    let ext = url
        .rsplit('/')
        .next()
        .and_then(|last| last.split('?').next())
        .and_then(|last| last.rsplit_once('.').map(|(_, ext)| ext))
        .filter(|ext| {
            (1..=4).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .unwrap_or("png");
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_+".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir.join(format!("{safe}.{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_both_ways() {
        assert_eq!(character("smile"), Some("😄"));
        assert_eq!(character("+1"), Some("👍"));
        assert_eq!(character("thumbsup"), Some("👍"));
        assert_eq!(character("+1::skin-tone-3"), Some("👍🏼"));
        assert_eq!(character("no_such_emoji"), None);
        assert_eq!(name_of("👍"), Some("+1"));
        assert_eq!(name_of("👍🏼"), Some("+1::skin-tone-3"));
        // with and without the variation selector
        assert_eq!(name_of("❤️"), Some("heart"));
        assert_eq!(name_of("❤"), Some("heart"));
    }

    #[test]
    fn workspace_emoji_follow_their_aliases() {
        let listed: serde_json::Map<String, Value> = serde_json::from_str(
            r#"{"partyparrot": "https://emoji.slack-edge.com/T1/partyparrot/abc.gif",
                "pp": "alias:partyparrot", "ppp": "alias:pp", "yes": "alias:white_check_mark",
                "loop": "alias:loop2", "loop2": "alias:loop", "gone": "alias:nothing_here"}"#,
        )
        .unwrap();
        let found = resolve(&listed);
        let parrot = Custom::Picture("https://emoji.slack-edge.com/T1/partyparrot/abc.gif".into());
        assert_eq!(found.get("partyparrot"), Some(&parrot));
        assert_eq!(found.get("ppp"), Some(&parrot));
        assert_eq!(found.get("yes"), Some(&Custom::Standard("✅")));
        assert_eq!(found.get("loop"), None);
        assert_eq!(found.get("gone"), None);
        let dir = Path::new("/c");
        assert_eq!(
            file(dir, "partyparrot", "https://e/x/abc.gif"),
            Path::new("/c/partyparrot.gif")
        );
        assert_eq!(
            file(dir, "a/b", "https://e/x/noext"),
            Path::new("/c/a_b.png")
        );
    }
}
