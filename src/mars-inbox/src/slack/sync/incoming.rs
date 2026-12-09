use serde_json::Value;

use crate::slack::text;
use crate::store;

use super::times::seconds;
use super::trim::trim;

#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::slack) struct Summary {
    pub count: u32,
    pub last: String,
    pub repliers: Vec<String>,
    pub following: Option<bool>,
    pub last_read: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::slack) struct Incoming {
    pub id: String,
    pub ts: i64,
    pub sender: String,
    pub sender_name: String,
    pub from_me: bool,
    pub kind: &'static str,
    pub text: String,
    pub parent: String,
    pub in_chat: bool,
    pub raw: Vec<u8>,
    pub summary: Option<Summary>,
}

const NOTICES: [&str; 25] = [
    "channel_join",
    "channel_leave",
    "channel_topic",
    "channel_purpose",
    "channel_name",
    "channel_archive",
    "channel_unarchive",
    "group_join",
    "group_leave",
    "group_topic",
    "group_purpose",
    "group_name",
    "group_archive",
    "group_unarchive",
    "pinned_item",
    "unpinned_item",
    "bot_add",
    "bot_remove",
    "channel_convert_to_private",
    "channel_convert_to_public",
    "channel_posting_permissions",
    "huddle_thread",
    "sh_room_created",
    "reminder_add",
    "app_conversation_join",
];

pub(in crate::slack) fn field<'a>(object: &'a Value, key: &str) -> &'a str {
    object.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn file_label(files: &[Value], kind: &str) -> String {
    let fallback = match kind {
        "image" => "Photo",
        "video" => "Video",
        "voice" => "Voice message",
        "audio" => "Audio",
        "document" => "File",
        _ => return String::new(),
    };
    let file = files.first();
    let name = |key: &str| {
        file.and_then(|f| f.get(key))
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
    };
    name("title")
        .or_else(|| name("name"))
        .unwrap_or(fallback)
        .to_string()
}

fn attachment_words(message: &Value, names: &dyn text::Names) -> String {
    message
        .get("attachments")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|attachment| {
            ["fallback", "text", "title"].iter().find_map(|key| {
                attachment
                    .get(*key)
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
            })
        })
        .map(|t| text::read_mrkdwn(t, names).text)
        .unwrap_or_default()
}

fn kind_of_files(files: &[Value]) -> Option<&'static str> {
    let file = files.iter().find(|f| {
        !matches!(
            f.get("mode").and_then(Value::as_str),
            Some("tombstone" | "hidden_by_limit")
        )
    })?;
    let mime = file
        .get("mimetype")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(
        if file.get("subtype").and_then(Value::as_str) == Some("slack_audio") {
            "voice"
        } else if mime.starts_with("image/") {
            "image"
        } else if mime.starts_with("video/") {
            "video"
        } else if mime.starts_with("audio/") {
            "audio"
        } else {
            "document"
        },
    )
}

fn sender_name(message: &Value) -> String {
    let text = |path: &[&str]| {
        path.iter()
            .try_fold(message, |at, key| at.get(*key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    [
        text(&["username"]),
        text(&["bot_profile", "name"]),
        text(&["user_profile", "display_name"]),
        text(&["user_profile", "real_name"]),
    ]
    .into_iter()
    .find(|name| !name.is_empty())
    .unwrap_or_default()
}

fn files_of(message: &Value) -> &[Value] {
    message
        .get("files")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn kind_of(subtype: &str, files: &[Value]) -> &'static str {
    if subtype == "tombstone" {
        "deleted"
    } else if NOTICES.contains(&subtype) {
        "notice"
    } else {
        kind_of_files(files).unwrap_or("text")
    }
}

fn words_of(message: &Value, kind: &str, files: &[Value], names: &dyn text::Names) -> String {
    let said = text::read_message(message, names).text;
    let label = file_label(files, kind);
    if kind == "deleted" {
        "This message was deleted".to_string()
    } else if !label.is_empty() {
        store::labelled(&label, &said)
    } else if said.trim().is_empty() {
        attachment_words(message, names)
    } else {
        said
    }
}

fn repliers_of(message: &Value) -> Vec<String> {
    message
        .get("reply_users")
        .and_then(Value::as_array)
        .map(|users| {
            users
                .iter()
                .rev()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn summary_of(message: &Value, parent: &str) -> Option<Summary> {
    let count = message
        .get("reply_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    (parent.is_empty() && (count > 0 || message.get("latest_reply").is_some())).then(|| Summary {
        count,
        last: field(message, "latest_reply").to_string(),
        repliers: repliers_of(message),
        following: message.get("subscribed").and_then(Value::as_bool),
        last_read: field(message, "last_read").to_string(),
    })
}

fn parent_of(message: &Value, id: &str) -> String {
    let thread = field(message, "thread_ts");
    if thread.is_empty() || thread == id {
        String::new()
    } else {
        thread.to_string()
    }
}

pub(in crate::slack) fn read(
    message: &Value,
    me: &str,
    names: &dyn text::Names,
) -> Option<Incoming> {
    let id = field(message, "ts").to_string();
    if id.is_empty() {
        return None;
    }
    let subtype = field(message, "subtype");
    if matches!(
        subtype,
        "message_replied" | "message_changed" | "message_deleted"
    ) {
        return None;
    }
    let parent = parent_of(message, &id);
    let sender = [field(message, "user"), field(message, "bot_id")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string();
    let files = files_of(message);
    let kind = kind_of(subtype, files);
    let words = words_of(message, kind, files, names);
    let summary = summary_of(message, &parent);
    Some(Incoming {
        ts: seconds(&id),
        from_me: !me.is_empty() && field(message, "user") == me,
        sender_name: sender_name(message),
        sender,
        kind,
        text: words,
        in_chat: subtype == "thread_broadcast" && !parent.is_empty(),
        parent,
        raw: serde_json::to_vec(&trim(message)).unwrap_or_default(),
        summary,
        id,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    struct NoNames;
    impl text::Names for NoNames {
        fn person(&self, id: &str) -> Option<String> {
            (id == "U1").then(|| "Alice".into())
        }
        fn channel(&self, _: &str) -> Option<String> {
            None
        }
        fn custom(&self, _: &str) -> bool {
            false
        }
    }

    #[test]
    fn a_message_with_replies_as_the_store_keeps_it() {
        let parent = json!({"type": "message", "user": "U1", "text": "lunch <@U_ME>?", "ts": "1700000000.000100",
            "thread_ts": "1700000000.000100", "reply_count": 3, "reply_users": ["U2", "U3"], "latest_reply": "1700000300.000100",
            "subscribed": true, "last_read": "1700000200.000100", "client_msg_id": "x", "team": "T1",
            "blocks": [{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [
                {"type": "text", "text": "lunch "}, {"type": "user", "user_id": "U_ME"}, {"type": "text", "text": "?"}]}]}]});
        let read = read(&parent, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (
                read.id.as_str(),
                read.ts,
                read.sender.as_str(),
                read.from_me
            ),
            ("1700000000.000100", 1_700_000_000, "U1", false)
        );
        assert_eq!(
            (read.kind, read.text.as_str(), read.parent.as_str()),
            ("text", "lunch @U_ME?", "")
        );
        let summary = read.summary.unwrap();
        assert_eq!(
            (summary.count, summary.repliers.clone(), summary.following),
            (3, vec!["U3".to_string(), "U2".to_string()], Some(true))
        );
        let kept: Value = serde_json::from_slice(&read.raw).unwrap();
        assert!(kept.get("client_msg_id").is_none() && kept.get("blocks").is_some());
    }

    #[test]
    fn a_reply_sent_to_the_chat_too() {
        let reply = json!({"type": "message", "subtype": "thread_broadcast", "user": "U_ME", "text": "sure", "ts": "1700000300.000100", "thread_ts": "1700000000.000100"});
        let reply = read(&reply, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (
                reply.parent.as_str(),
                reply.in_chat,
                reply.from_me,
                reply.summary.is_none()
            ),
            ("1700000000.000100", true, true, true)
        );
    }

    #[test]
    fn a_bot_message_says_its_attachment() {
        let bot = json!({"type": "message", "subtype": "bot_message", "bot_id": "B1", "username": "Deploys", "text": "", "ts": "5.0",
            "attachments": [{"fallback": "Deployed *main*", "color": "good", "fields": [1, 2]}]});
        let bot = read(&bot, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (
                bot.sender.as_str(),
                bot.sender_name.as_str(),
                bot.text.as_str()
            ),
            ("B1", "Deploys", "Deployed *main*")
        );
        let kept: Value = serde_json::from_slice(&bot.raw).unwrap();
        assert!(kept["attachments"][0].get("fields").is_none());
    }

    #[test]
    fn a_join_is_a_notice() {
        let joined = json!({"type": "message", "subtype": "channel_join", "user": "U1", "text": "<@U1> has joined the channel", "ts": "6.0"});
        let joined = read(&joined, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (joined.kind, joined.text.as_str()),
            ("notice", "@Alice has joined the channel")
        );
    }

    #[test]
    fn files_say_their_kind() {
        let photo = json!({"type": "message", "user": "U1", "text": "", "ts": "7.0", "files": [
            {"id": "F1", "name": "IMG_1.jpg", "title": "IMG_1.jpg", "mimetype": "image/jpeg", "size": 1000, "url_private": "https://files.slack.com/x",
             "thumb_64": "drop me", "original_w": 800, "original_h": 600}]});
        let photo = read(&photo, "U_ME", &NoNames).unwrap();
        assert_eq!((photo.kind, photo.text.as_str()), ("image", "IMG_1.jpg"));
        let kept: Value = serde_json::from_slice(&photo.raw).unwrap();
        assert!(
            kept["files"][0].get("thumb_64").is_none()
                && kept["files"][0].get("original_w").is_some()
        );

        let clip = json!({"type": "message", "user": "U1", "text": "", "ts": "8.0", "files": [{"id": "F2", "subtype": "slack_audio", "mimetype": "audio/webm"}]});
        assert_eq!(read(&clip, "U_ME", &NoNames).unwrap().kind, "voice");
    }

    #[test]
    fn deleted_changed_and_unstamped_messages() {
        let gone = json!({"type": "message", "subtype": "tombstone", "text": "This message was deleted.", "ts": "9.0", "reply_count": 2});
        assert_eq!(read(&gone, "U_ME", &NoNames).unwrap().kind, "deleted");
        assert!(
            read(
                &json!({"type": "message", "subtype": "message_changed", "ts": "1.0"}),
                "U_ME",
                &NoNames
            )
            .is_none()
        );
        assert!(
            read(
                &json!({"type": "message", "text": "no ts"}),
                "U_ME",
                &NoNames
            )
            .is_none()
        );
    }
}
