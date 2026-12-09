use serde_json::Value;

use super::blocks::{self, Labels};
use super::mrkdwn;
use super::names::Names;

#[derive(Debug, Default, Clone, PartialEq)]
pub(in crate::slack) struct Read {
    pub text: String,
    pub mentions: Vec<String>,
    pub mention_ids: Vec<String>,
    pub links: Vec<(String, String)>,
    pub emoji: Vec<String>,
}

impl Read {
    pub(super) fn mention(&mut self, sign: char, name: &str, id: &str) {
        self.text.push(sign);
        self.text.push_str(name);
        self.mentions.push(name.to_string());
        self.mention_ids.push(id.to_string());
    }

    pub(super) fn custom(&mut self, name: &str) {
        self.text.push(':');
        self.text.push_str(name);
        self.text.push(':');
        if !self.emoji.iter().any(|e| e == name) {
            self.emoji.push(name.to_string());
        }
    }
}

pub(in crate::slack) fn read_message(message: &Value, names: &dyn Names) -> Read {
    let text = message
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let labels = Labels::of(text);
    if let Some(blocks) = message.get("blocks").and_then(Value::as_array)
        && let Some(read) = blocks::read_blocks(blocks, names, &labels)
        && !read.text.trim().is_empty()
    {
        return read;
    }
    mrkdwn::read_mrkdwn(text, names)
}
