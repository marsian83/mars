use serde_json::Value;

use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    ACCESSIBILITY_REDUCE_MOTION, ACCESSIBILITY_REDUCE_TRANSPARENCY, ACCESSIBILITY_SAME_SOUND,
    ACCESSIBILITY_ZOOM_KEYS, AccessibilitySetting, Entry,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    ReduceMotion(bool),
    ReduceTransparency(bool),
    ZoomKeys(bool),
    SameSound(bool),
}

impl Change {
    pub(super) fn asked(args: &Value) -> Result<Change, CmdError> {
        let refused = || {
            CmdError::bad_request(format!(
                "one of {ACCESSIBILITY_REDUCE_MOTION}, {ACCESSIBILITY_REDUCE_TRANSPARENCY}, \
                 {ACCESSIBILITY_ZOOM_KEYS} and {ACCESSIBILITY_SAME_SOUND}: true or false"
            ))
        };
        let mut asked = args.as_object().ok_or_else(refused)?.iter();
        let (Some((key, Value::Bool(on))), None) = (asked.next(), asked.next()) else {
            return Err(refused());
        };
        match key.as_str() {
            ACCESSIBILITY_REDUCE_MOTION => Ok(Change::ReduceMotion(*on)),
            ACCESSIBILITY_REDUCE_TRANSPARENCY => Ok(Change::ReduceTransparency(*on)),
            ACCESSIBILITY_ZOOM_KEYS => Ok(Change::ZoomKeys(*on)),
            ACCESSIBILITY_SAME_SOUND => Ok(Change::SameSound(*on)),
            _ => Err(refused()),
        }
    }

    pub(super) fn applied_to(self, before: AccessibilitySetting) -> AccessibilitySetting {
        match self {
            Change::ReduceMotion(reduce_motion) => AccessibilitySetting {
                reduce_motion,
                ..before
            },
            Change::ReduceTransparency(reduce_transparency) => AccessibilitySetting {
                reduce_transparency,
                ..before
            },
            Change::ZoomKeys(zoom_keys) => AccessibilitySetting {
                zoom_keys,
                ..before
            },
            Change::SameSound(same_sound) => AccessibilitySetting {
                same_sound,
                ..before
            },
        }
    }

    pub(super) fn entry(self) -> (&'static str, Entry) {
        let (key, on) = match self {
            Change::ReduceMotion(on) => (ACCESSIBILITY_REDUCE_MOTION, on),
            Change::ReduceTransparency(on) => (ACCESSIBILITY_REDUCE_TRANSPARENCY, on),
            Change::ZoomKeys(on) => (ACCESSIBILITY_ZOOM_KEYS, on),
            Change::SameSound(on) => (ACCESSIBILITY_SAME_SOUND, on),
        };
        (key, if on { Entry::Flag(true) } else { Entry::Absent })
    }
}
