
use serde_json::Value;

use super::*;

const GOLDENS: &str = include_str!("../../../../../goldens/inbox_look.jsonl");

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn rich_text_codes_and_emoji_against_their_python() {
    let (mut marked, mut codes, mut emoji, mut excerpts) = (0, 0, 0, 0);
    for line in GOLDENS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        if let Some(t) = c.get("markup").and_then(Value::as_str) {
            assert_eq!(markup(t, &strings(&c["mentions"])), c["styled"], "{line}");
            marked += 1;
        } else if let Some(t) = c.get("code").and_then(Value::as_str) {
            assert_eq!(
                one_time_code(t),
                c["out"].as_str().map(String::from),
                "{line}"
            );
            codes += 1;
        } else if let Some(t) = c.get("big").and_then(Value::as_str) {
            assert_eq!(big(t), c["out"].as_bool().unwrap(), "{line}");
            assert_eq!(emoji_style(t), c["emoji_style"], "{line}");
            emoji += 1;
        } else if let Some(t) = c.get("excerpt").and_then(Value::as_str) {
            let query = c["query"].as_str().unwrap();
            assert_eq!(with_spaces_kept(&excerpt(t, query)), c["styled"], "{line}");
            excerpts += 1;
        }
    }
    assert_eq!((marked, codes, emoji, excerpts), (2516, 305, 93, 12));
}
