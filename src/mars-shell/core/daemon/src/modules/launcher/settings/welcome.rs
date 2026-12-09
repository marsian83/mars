use serde_json::json;

use super::sources::Sources;
use crate::modules::launcher::act::Act;
use crate::modules::launcher::things::Thing;
use crate::modules::welcome;

const GLYPH_CHECKLIST: &str = "\u{F0756}";
const KEY: &str = "welcome:finish";
const WEIGHT: f64 = 0.85;

pub(super) fn things(sources: &dyn Sources) -> Vec<Thing> {
    let Some(left) = sources.setup_left().filter(|left| *left > 0) else {
        return Vec::new();
    };
    vec![
        Thing::new(
            "Finish setting up".into(),
            "Welcome",
            "welcome setup set up get started finish setting up phone fingerprint",
        )
        .glyph(GLYPH_CHECKLIST)
        .sub(welcome::things_left(left))
        .weight(WEIGHT)
        .key(KEY.into())
        .act(Act::command("welcome.open", json!({}))),
    ]
}
