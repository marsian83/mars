use serde_json::{Map, Value, json};

use super::super::look::text;
use super::super::markup;
use super::strings;
use crate::util::py;

fn yours(m: &Map<String, Value>) -> Vec<String> {
    let answered = strings(m, "yours");
    let yours = if answered.is_empty() {
        vec![text(m, "reacted").to_string()]
    } else {
        answered
    };
    yours
        .iter()
        .map(|emoji| markup::emoji_style(emoji))
        .collect()
}

pub(super) fn reaction_pills(m: &Map<String, Value>) -> Vec<Value> {
    let mine = yours(m);
    let custom = markup::custom_emoji(m);
    let mut counts: Vec<(String, u64)> = Vec::new();
    let mut said: Vec<(String, u64)> = Vec::new();
    for word in py::split(text(m, "reactions")) {
        match (word.parse::<u64>(), said.last_mut()) {
            (Ok(count), Some(last)) if word.bytes().all(|b| b.is_ascii_digit()) => last.1 = count,
            _ => said.push((word.to_string(), 1)),
        }
    }
    for (emoji, count) in said {
        let styled = markup::emoji_style(&emoji);
        match counts.iter_mut().find(|(known, _)| *known == styled) {
            Some(known) => known.1 += count,
            None => counts.push((styled, count)),
        }
    }
    counts
        .into_iter()
        .map(|(emoji, count)| {
            let mut pill = json!({"mine": mine.contains(&emoji), "emoji": emoji, "count": count});
            if let Some(found) = custom.iter().find(|e| e.name == emoji) {
                pill["picture"] = found.picture.clone().into();
            }
            pill
        })
        .collect()
}
