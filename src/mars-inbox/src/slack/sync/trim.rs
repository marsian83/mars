use serde_json::Value;

const MESSAGE_KEYS: [&str; 22] = [
    "type",
    "subtype",
    "ts",
    "thread_ts",
    "user",
    "bot_id",
    "username",
    "text",
    "blocks",
    "reactions",
    "edited",
    "reply_count",
    "reply_users",
    "latest_reply",
    "subscribed",
    "last_read",
    "bot_profile",
    "icons",
    "files",
    "attachments",
    "user_profile",
    "app_id",
];
const FILE_KEYS: [&str; 17] = [
    "id",
    "name",
    "title",
    "mimetype",
    "filetype",
    "size",
    "url_private",
    "url_private_download",
    "original_w",
    "original_h",
    "duration_ms",
    "subtype",
    "mode",
    "thumb_360",
    "thumb_360_w",
    "thumb_360_h",
    "transcription",
];
const ATTACHMENT_KEYS: [&str; 14] = [
    "fallback",
    "title",
    "title_link",
    "text",
    "pretext",
    "author_name",
    "from_url",
    "original_url",
    "image_url",
    "thumb_url",
    "service_name",
    "footer",
    "is_msg_unfurl",
    "image_width",
];
const PROFILE_KEYS: [&str; 3] = ["display_name", "real_name", "image_72"];
const KEPT_ATTACHMENTS: usize = 5;

fn pick(from: &Value, keys: &[&str]) -> Value {
    let mut out = serde_json::Map::new();
    for key in keys {
        if let Some(value) = from.get(*key) {
            out.insert((*key).to_string(), value.clone());
        }
    }
    Value::Object(out)
}

pub(super) fn trim(message: &Value) -> Value {
    let mut kept = pick(message, &MESSAGE_KEYS);
    if let Some(files) = message.get("files").and_then(Value::as_array) {
        kept["files"] = Value::Array(files.iter().map(|f| pick(f, &FILE_KEYS)).collect());
    }
    if let Some(attachments) = message.get("attachments").and_then(Value::as_array) {
        kept["attachments"] = Value::Array(
            attachments
                .iter()
                .take(KEPT_ATTACHMENTS)
                .map(|a| pick(a, &ATTACHMENT_KEYS))
                .collect(),
        );
    }
    if let Some(profile) = message.get("user_profile") {
        kept["user_profile"] = pick(profile, &PROFILE_KEYS);
    }
    kept
}
