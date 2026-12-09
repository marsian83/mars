use serde_json::{Value, json};

pub(super) const ANSWERED: &str = "welcome.note";
const APP: &str = "Mars";
const KEY: &str = "mars-welcome";
const BODY_CLICK: &str = "default";
const OPEN: &str = "open";
const OPEN_LABEL: &str = "Open";

#[must_use]
pub(crate) fn things_left(left: usize) -> String {
    if left == 1 {
        "1 thing left".into()
    } else {
        format!("{left} things left")
    }
}

#[must_use]
pub(super) fn finish_setting_up(left: usize) -> Value {
    json!({
        "app": APP,
        "summary": "Finish setting up",
        "body": format!("{}, about a minute.", things_left(left)),
        "key": KEY,
        "actions": [[BODY_CLICK, OPEN_LABEL], [OPEN, OPEN_LABEL]],
        "answer_to": ANSWERED,
    })
}
