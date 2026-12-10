use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde_json::{Value, json};

use crate::util::colour::Rgba;

const FALLBACK: &str = "@define-color bg #2E3440; @define-color fg #D8DEE9; @define-color accent #88C0D0;\
@define-color green #A3BE8C; @define-color red #BF616A; @define-color yellow #EBCB8B;";
const DARK_BELOW: f64 = 0.5;

#[must_use]
pub fn file_mtime(file: &Path) -> i64 {
    fs::metadata(file)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

#[must_use]
pub fn colors_state(text: &str, mtime: i64) -> Value {
    let mut state = colours_shown(text);
    state["mtime"] = json!(mtime);
    state
}

#[must_use]
pub fn colours_shown(text: &str) -> Value {
    let colors = parse(&format!("{FALLBACK}{text}"));
    let dark = colors
        .get("bg")
        .and_then(|bg| Rgba::from_hex(bg))
        .is_none_or(|background| luminance(background) < DARK_BELOW);
    json!({"dark": dark, "colors": colors})
}

#[must_use]
fn parse(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for part in text.split([';', '\n']) {
        let words: Vec<&str> = part.split_whitespace().collect();
        if let ["@define-color", name, value @ ..] = words.as_slice()
            && !value.is_empty()
        {
            out.insert(name.to_string(), value.join(" "));
        }
    }
    out
}

fn luminance(color: Rgba) -> f64 {
    let [red, green, blue] = color.units();
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_definition_wins_and_comments_are_ignored() {
        let colors = parse(&format!(
            "{FALLBACK}/* Generated */\n@define-color bg         #ECEFF4;\n@define-color border_glow rgba(136, 192, 208, 0.682);"
        ));
        assert_eq!(colors["bg"], "#ECEFF4");
        assert_eq!(
            colors["fg"], "#D8DEE9",
            "the fallback fills what the file lacks"
        );
        assert_eq!(colors["border_glow"], "rgba(136, 192, 208, 0.682)");
        assert!(luminance(Rgba::from_hex("#ECEFF4").unwrap()) > DARK_BELOW);
        assert!(luminance(Rgba::from_hex("#2E3440").unwrap()) < DARK_BELOW);
        assert!(luminance(Rgba::from_hex("#fff").unwrap()) > DARK_BELOW);
    }
}
