use serde_json::Value;

use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::{
    ACCESSIBILITY_FLASH, ACCESSIBILITY_FLASH_COLOUR, ACCESSIBILITY_REDUCE_MOTION,
    ACCESSIBILITY_REDUCE_TRANSPARENCY, ACCESSIBILITY_SAME_SOUND, ACCESSIBILITY_ZOOM_KEYS,
    AccessibilitySetting, Entry, FlashColour,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    ReduceMotion(bool),
    ReduceTransparency(bool),
    ZoomKeys(bool),
    SameSound(bool),
    Flash(bool),
    Colour(FlashColour),
}

impl Change {
    pub(super) fn asked(args: &Value) -> Result<Change, CmdError> {
        let refused = || {
            CmdError::bad_request(format!(
                "one of {ACCESSIBILITY_REDUCE_MOTION}, {ACCESSIBILITY_REDUCE_TRANSPARENCY}, \
                 {ACCESSIBILITY_ZOOM_KEYS}, {ACCESSIBILITY_SAME_SOUND} and {ACCESSIBILITY_FLASH}: \
                 true or false, or {ACCESSIBILITY_FLASH_COLOUR}: one of {}",
                FlashColour::ALL.map(FlashColour::name).join(", ")
            ))
        };
        let mut asked = args.as_object().ok_or_else(refused)?.iter();
        let (Some((key, value)), None) = (asked.next(), asked.next()) else {
            return Err(refused());
        };
        match (key.as_str(), value) {
            (ACCESSIBILITY_REDUCE_MOTION, Value::Bool(on)) => Ok(Change::ReduceMotion(*on)),
            (ACCESSIBILITY_REDUCE_TRANSPARENCY, Value::Bool(on)) => {
                Ok(Change::ReduceTransparency(*on))
            }
            (ACCESSIBILITY_ZOOM_KEYS, Value::Bool(on)) => Ok(Change::ZoomKeys(*on)),
            (ACCESSIBILITY_SAME_SOUND, Value::Bool(on)) => Ok(Change::SameSound(*on)),
            (ACCESSIBILITY_FLASH, Value::Bool(on)) => Ok(Change::Flash(*on)),
            (ACCESSIBILITY_FLASH_COLOUR, Value::String(name)) => FlashColour::named(name)
                .map(Change::Colour)
                .ok_or_else(refused),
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
            Change::Flash(flash) => AccessibilitySetting { flash, ..before },
            Change::Colour(flash_colour) => AccessibilitySetting {
                flash_colour,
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
            Change::Flash(on) => (ACCESSIBILITY_FLASH, on),
            Change::Colour(colour) => return (ACCESSIBILITY_FLASH_COLOUR, colour_entry(colour)),
        };
        (key, if on { Entry::Flag(true) } else { Entry::Absent })
    }
}

fn colour_entry(colour: FlashColour) -> Entry {
    if colour == FlashColour::default() {
        Entry::Absent
    } else {
        Entry::Text(colour.name().into())
    }
}
