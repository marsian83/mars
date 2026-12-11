use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::hash::hash_of;
use crate::hash::is_hash;

pub(crate) const REPLY_ACTION: &str = "inline-reply";
const ACTION_PREFIX: &str = "device-action:";
const APP_SEPARATOR: char = '\u{2063}';
const LONGEST_KEY: usize = 512;
const LONGEST_APP: usize = 256;
const LONGEST_NAME: usize = 120;
const LONGEST_TITLE: usize = 300;
const LONGEST_TEXT: usize = 4000;
const LONGEST_ACTION_ID: usize = 32;
const LONGEST_LABEL: usize = 60;
const MOST_ACTIONS: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct NoteAction {
    pub(crate) id: String,
    pub(crate) label: String,
}

impl NoteAction {
    fn is_whole(&self) -> bool {
        !self.id.is_empty() && self.id.len() <= LONGEST_ACTION_ID && !self.label.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceNote {
    pub(crate) key: String,
    pub(crate) app: String,
    pub(crate) app_name: String,
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) icon: Option<String>,
    #[serde(default)]
    pub(crate) actions: Vec<NoteAction>,
    #[serde(default)]
    pub(crate) reply: Option<NoteAction>,
    #[serde(default)]
    pub(crate) chat: bool,
    #[serde(default, skip_serializing)]
    pub(crate) silent: bool,
    #[serde(default, skip_serializing)]
    pub(crate) clearable: bool,
    #[serde(default, skip_serializing)]
    pub(crate) posted: u64,
}

#[derive(Debug, PartialEq)]
pub(crate) struct LaptopNote {
    pub(crate) replaces: u32,
    pub(crate) summary: String,
    pub(crate) body: String,
    pub(crate) actions: Vec<String>,
    pub(crate) silent: bool,
    pub(crate) chat: bool,
    pub(crate) picture: Option<String>,
    pub(crate) reply_error: Option<String>,
}

impl DeviceNote {
    pub(crate) fn read(body: &Value) -> Option<Self> {
        let mut note = Self::deserialize(body).ok()?;
        if note.key.is_empty() || note.key.len() > LONGEST_KEY || !is_package(&note.app) {
            return None;
        }
        note.app_name = clipped(&note.app_name, LONGEST_NAME).replace(APP_SEPARATOR, "");
        if note.app_name.is_empty() {
            note.app_name.clone_from(&note.app);
        }
        note.title = clipped(&note.title, LONGEST_TITLE).replace(APP_SEPARATOR, "");
        note.text = clipped(&note.text, LONGEST_TEXT);
        if note.title.is_empty() && note.text.is_empty() {
            return None;
        }
        note.icon = note.icon.filter(|icon| is_hash(icon));
        note.actions.truncate(MOST_ACTIONS);
        for action in note.actions.iter_mut().chain(note.reply.as_mut()) {
            action.label = clipped(&action.label, LONGEST_LABEL);
        }
        note.actions.retain(NoteAction::is_whole);
        note.reply = note.reply.filter(NoteAction::is_whole);
        Some(note)
    }

    pub(crate) fn fingerprint(&self) -> String {
        hash_of(&serde_json::to_vec(self).unwrap_or_default())
    }

    pub(crate) fn on_laptop(&self, device_name: &str) -> LaptopNote {
        let (heading, body) = if self.title.is_empty() {
            (self.text.as_str(), "")
        } else {
            (self.title.as_str(), self.text.as_str())
        };
        let mut actions = Vec::new();
        for action in &self.actions {
            actions.push(format!("{ACTION_PREFIX}{}", action.id));
            actions.push(action.label.clone());
        }
        if let Some(reply) = &self.reply {
            actions.push(REPLY_ACTION.to_owned());
            actions.push(reply.label.clone());
        }
        LaptopNote {
            replaces: 0,
            summary: format!("{} on {device_name}{APP_SEPARATOR}{heading}", self.app_name),
            body: escaped(body),
            actions,
            silent: self.silent,
            chat: self.chat,
            picture: None,
            reply_error: None,
        }
    }
}

pub(crate) fn device_action(laptop_action: &str) -> Option<&str> {
    laptop_action.strip_prefix(ACTION_PREFIX)
}

pub(crate) fn is_package(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= LONGEST_APP
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'_')
}

fn clipped(text: &str, most_chars: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(most_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn told() -> Value {
        json!({
            "key": "0|org.example.chat|7|null|10123",
            "app": "org.example.chat",
            "appName": "Chat",
            "title": "Alice",
            "text": "see you at <b>5</b> & bring snacks",
            "icon": "0123456789abcdef",
            "actions": [{"id": "0", "label": "Mark as read"}],
            "reply": {"id": "1", "label": "Reply"},
            "chat": true,
            "silent": false,
            "clearable": true,
        })
    }

    #[test]
    fn a_full_note_reads() {
        let note = DeviceNote::read(&told()).unwrap();
        assert_eq!(note.app_name, "Chat");
        assert_eq!(note.icon.as_deref(), Some("0123456789abcdef"));
        assert_eq!(note.actions.len(), 1);
        assert!(note.clearable && note.chat && !note.silent);
    }

    #[test]
    fn a_note_without_key_package_or_words_is_dropped() {
        for (field, value) in [
            ("key", json!("")),
            ("app", json!("../escape")),
            ("app", json!("")),
        ] {
            let mut body = told();
            body[field] = value;
            assert!(DeviceNote::read(&body).is_none(), "{field}");
        }
        let mut body = told();
        body["title"] = json!("");
        body["text"] = json!("");
        assert!(DeviceNote::read(&body).is_none());
    }

    #[test]
    fn a_bad_icon_hash_is_ignored() {
        let mut body = told();
        body["icon"] = json!("../../etc/passwd");
        assert_eq!(DeviceNote::read(&body).unwrap().icon, None);
    }

    #[test]
    fn the_laptop_note_names_app_and_device_and_escapes_the_body() {
        let shown = DeviceNote::read(&told()).unwrap().on_laptop("Tablet");
        assert_eq!(shown.summary, "Chat on Tablet\u{2063}Alice");
        assert_eq!(
            shown.body,
            "see you at &lt;b&gt;5&lt;/b&gt; &amp; bring snacks"
        );
        assert_eq!(
            shown.actions,
            ["device-action:0", "Mark as read", "inline-reply", "Reply"]
        );
        assert_eq!(device_action(&shown.actions[0]), Some("0"));
        assert_eq!(device_action("default"), None);
    }

    #[test]
    fn a_note_without_title_uses_its_text_as_heading() {
        let mut body = told();
        body["title"] = json!("");
        let shown = DeviceNote::read(&body).unwrap().on_laptop("Tablet");
        assert!(
            shown
                .summary
                .ends_with("see you at <b>5</b> & bring snacks")
        );
        assert_eq!(shown.body, "");
    }

    #[test]
    fn silence_and_clearing_leave_the_fingerprint_alone() {
        let note = DeviceNote::read(&told()).unwrap();
        let mut quiet = told();
        quiet["silent"] = json!(true);
        quiet["clearable"] = json!(false);
        assert_eq!(
            DeviceNote::read(&quiet).unwrap().fingerprint(),
            note.fingerprint()
        );
        let mut changed = told();
        changed["text"] = json!("running late");
        assert_ne!(
            DeviceNote::read(&changed).unwrap().fingerprint(),
            note.fingerprint()
        );
    }

    #[test]
    fn long_text_is_cut_and_extra_actions_dropped() {
        let mut body = told();
        body["text"] = json!("a".repeat(LONGEST_TEXT * 2));
        body["actions"] = json!([
            {"id": "0", "label": "One"},
            {"id": "1", "label": "Two"},
            {"id": "2", "label": "Three"},
            {"id": "3", "label": "Four"},
        ]);
        let note = DeviceNote::read(&body).unwrap();
        assert_eq!(note.text.chars().count(), LONGEST_TEXT);
        assert_eq!(note.actions.len(), MOST_ACTIONS);
    }
}
