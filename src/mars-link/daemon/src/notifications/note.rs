use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::hash::hash_of;
use crate::hash::is_hash;

pub(crate) const REPLY_ACTION: &str = "inline-reply";
const TAP_ACTION: &str = "default";
const TAP_LABEL: &str = "Open";
const TAP_ID: &str = "tap";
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) opens_screen: bool,
}

impl NoteAction {
    pub(crate) fn tap() -> Self {
        Self {
            id: TAP_ID.to_owned(),
            label: String::new(),
            opens_screen: true,
        }
    }

    pub(crate) fn is_tap(&self) -> bool {
        self.id == TAP_ID
    }

    fn is_whole(&self) -> bool {
        !self.id.is_empty() && self.id.len() <= LONGEST_ACTION_ID && !self.label.is_empty()
    }

    fn place(&self) -> u32 {
        self.id.parse().unwrap_or(u32::MAX)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the packet's own independent yes/no fields"
)]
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
    #[serde(default, skip_serializing)]
    screens: Vec<NoteAction>,
    #[serde(default)]
    pub(crate) reply: Option<NoteAction>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) opens: bool,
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
pub(crate) struct App {
    pub(crate) package: String,
    pub(crate) name: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct LaptopNote {
    pub(crate) app: Option<App>,
    pub(crate) replaces: u32,
    pub(crate) summary: String,
    pub(crate) body: String,
    pub(crate) actions: Vec<String>,
    pub(crate) silent: bool,
    pub(crate) posted: u64,
    pub(crate) chat: bool,
    pub(crate) picture: Option<String>,
    pub(crate) reply_error: Option<String>,
}

impl LaptopNote {
    pub(crate) fn plain(summary: String, body: &str) -> Self {
        Self {
            app: None,
            replaces: 0,
            summary,
            body: escaped(body),
            actions: Vec::new(),
            silent: false,
            posted: 0,
            chat: false,
            picture: None,
            reply_error: None,
        }
    }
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
        note.take_in_screens();
        note.actions.truncate(MOST_ACTIONS);
        for action in note.actions.iter_mut().chain(note.reply.as_mut()) {
            action.label = clipped(&action.label, LONGEST_LABEL);
        }
        note.actions.retain(NoteAction::is_whole);
        note.reply = note.reply.filter(NoteAction::is_whole);
        Some(note)
    }

    fn take_in_screens(&mut self) {
        for action in &mut self.actions {
            action.opens_screen = false;
        }
        for mut screen in std::mem::take(&mut self.screens) {
            screen.opens_screen = true;
            self.actions.push(screen);
        }
        self.actions.sort_by_key(NoteAction::place);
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
        if self.opens {
            actions.push(TAP_ACTION.to_owned());
            actions.push(TAP_LABEL.to_owned());
        }
        for action in &self.actions {
            actions.push(format!("{ACTION_PREFIX}{}", action.id));
            actions.push(action.label.clone());
        }
        if let Some(reply) = &self.reply {
            actions.push(REPLY_ACTION.to_owned());
            actions.push(reply.label.clone());
        }
        LaptopNote {
            app: Some(App {
                package: self.app.clone(),
                name: self.app_name.clone(),
            }),
            replaces: 0,
            summary: format!("{} on {device_name}{APP_SEPARATOR}{heading}", self.app_name),
            body: escaped(body),
            actions,
            silent: self.silent,
            posted: self.posted,
            chat: self.chat,
            picture: None,
            reply_error: None,
        }
    }
}

pub(crate) fn device_action(laptop_action: &str) -> Option<&str> {
    if laptop_action == TAP_ACTION {
        return Some(TAP_ID);
    }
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
        assert_eq!(device_action("inline-reply"), None);
    }

    #[test]
    fn a_note_that_opens_something_takes_a_click() {
        let quiet = DeviceNote::read(&told()).unwrap();
        let mut body = told();
        body["opens"] = json!(true);
        let opens = DeviceNote::read(&body).unwrap();
        let shown = opens.on_laptop("Tablet");
        assert_eq!(shown.actions[..2], ["default", "Open"]);
        assert_eq!(device_action("default"), Some("tap"));
        assert_ne!(opens.fingerprint(), quiet.fingerprint());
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

    #[test]
    fn buttons_that_open_a_screen_take_their_place_among_the_others() {
        let mut body = told();
        body["actions"] = json!([
            {"id": "0", "label": "Archive", "opens_screen": true},
            {"id": "3", "label": "Mute"},
        ]);
        body["screens"] = json!([
            {"id": "1", "label": "Look ahead"},
            {"id": "4", "label": "Open"},
        ]);
        let note = DeviceNote::read(&body).unwrap();
        let read: Vec<(&str, bool)> = note
            .actions
            .iter()
            .map(|action| (action.label.as_str(), action.opens_screen))
            .collect();
        assert_eq!(
            read,
            [("Archive", false), ("Look ahead", true), ("Mute", false)]
        );
        let shown = note.on_laptop("Tablet");
        assert_eq!(shown.actions[2..4], ["device-action:1", "Look ahead"]);
    }

    #[test]
    fn a_plain_note_escapes_its_body() {
        let plain = LaptopNote::plain(
            "Continue on Tablet".to_owned(),
            "\u{201c}A & B\u{201d} opens there.",
        );
        assert_eq!(plain.body, "\u{201c}A &amp; B\u{201d} opens there.");
        assert!(plain.actions.is_empty());
    }

    #[test]
    fn a_button_starting_to_open_a_screen_changes_the_fingerprint() {
        let quiet = DeviceNote::read(&told()).unwrap();
        let mut body = told();
        body["screens"] = body["actions"].clone();
        body["actions"] = json!([]);
        let screen = DeviceNote::read(&body).unwrap();
        assert_eq!(screen.actions.len(), 1);
        assert_ne!(screen.fingerprint(), quiet.fingerprint());
    }
}
