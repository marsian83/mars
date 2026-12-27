use serde_json::{Value, json};

use super::center::group_of;
use super::markup;
use super::note::{CRITICAL, INLINE_REPLY_ACTION, IconWearer, Note, Reply};
use super::origin::{Origin, shortened};
use crate::util::py;

const ACTIONS_SHOWN: usize = 3;

#[must_use]
pub(super) fn row_without_its_words(note: &Note) -> Value {
    let app = note.app_for_others.as_deref();
    let app = app.or(note.origin.sender().map(|sender| sender.name.as_str()));
    if let Origin::Mars { said_to_others, .. } = &note.origin {
        let Some(said) = said_to_others else {
            return row(note);
        };
        return row(&Note {
            summary: said.summary.clone(),
            body_as_sent: said.body.clone(),
            picture_file: None,
            code: None,
            reply: None,
            ..note.clone()
        });
    }
    let summary = if note.is_call {
        "Incoming call"
    } else {
        "New notification"
    };
    let actions = if note.is_call {
        note.actions_but_default.clone()
    } else {
        Vec::new()
    };
    row(&Note {
        app: app.unwrap_or(&note.app).into(),
        app_id: String::new(),
        summary: summary.into(),
        body_as_sent: String::new(),
        actions_but_default: actions,
        picture_file: None,
        code: None,
        reply: None,
        ..note.clone()
    })
}

#[must_use]
pub(super) fn row(note: &Note) -> Value {
    let theme_icons = if note.theme_icon.is_empty() {
        vec![]
    } else {
        vec![note.theme_icon.clone()]
    };
    let reply = note
        .reply_label()
        .map(|label| reply_row(label, note.reply.as_ref()));
    let buttons_beside_reply = ACTIONS_SHOWN - usize::from(reply.is_some());
    let actions: Vec<Value> = note
        .actions_but_default
        .iter()
        .filter(|(key, _)| key != INLINE_REPLY_ACTION)
        .take(buttons_beside_reply)
        .map(|(key, label)| json!([key, label]))
        .collect();
    json!({
        "id": note.id.to_string(),
        "app": shortened(&note.app),
        "group": group_of(note),
        "key": note.origin.key(),
        "icons": theme_icons,
        "icon_is_app": note.icon_wearer == IconWearer::App,
        "picture": note.picture_file,
        "summary": py::split(&note.summary).join(" "),
        "body": markup::sanitize(&note.body_as_sent),
        "actions": actions,
        "reply": reply,
        "default": note.default,
        "urgency": note.urgency,
        "critical": note.urgency == CRITICAL,
        "code": note.code,
        "resident": note.resident,
        "transient": note.transient,
        "ts": epoch_ms(note.posted_epoch_s),
    })
}

fn reply_row(label: &str, reply: Option<&Reply>) -> Value {
    let (state, text, error) = match reply {
        None => ("", "", ""),
        Some(Reply::Sending { text }) => ("sending", text.as_str(), ""),
        Some(Reply::Sent) => ("sent", "", ""),
        Some(Reply::Failed { text, error }) => ("failed", text.as_str(), error.as_str()),
    };
    json!({"label": label, "state": state, "text": text, "error": error})
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Python's int(): toward zero; an epoch in ms is far inside i64"
)]
pub(super) fn epoch_ms(epoch_s: f64) -> i64 {
    (epoch_s * 1000.0).trunc() as i64
}
