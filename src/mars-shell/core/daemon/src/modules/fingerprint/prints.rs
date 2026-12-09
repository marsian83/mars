use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use serde_json::{Value, json};

use crate::mailbox::CmdError;

const SLOTS: [&str; 10] = [
    "left-thumb",
    "left-index-finger",
    "left-middle-finger",
    "left-ring-finger",
    "left-little-finger",
    "right-thumb",
    "right-index-finger",
    "right-middle-finger",
    "right-ring-finger",
    "right-little-finger",
];
const SUGGESTIONS: [&str; 10] = [
    "Right thumb",
    "Right index",
    "Right middle",
    "Right ring",
    "Right little",
    "Left thumb",
    "Left index",
    "Left middle",
    "Left ring",
    "Left little",
];
pub(super) const MOST: usize = SLOTS.len();
const NAME_MOST_CHARACTERS: usize = 40;
pub(super) const FULL: &str = "10 is the most. Remove one to add another.";
const TOO_LONG: &str = "A name is at most 40 characters";
const UNSHOWABLE: &str = "A name can't hold control or text-direction characters";
const TEXT_DIRECTION_EMBEDDINGS: RangeInclusive<char> = '\u{202a}'..='\u{202e}';
const TEXT_DIRECTION_ISOLATES: RangeInclusive<char> = '\u{2066}'..='\u{2069}';
const TAKEN: &str = "Another fingerprint is called that";
const EXISTS: &str = "exists";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Slot(usize);

impl Slot {
    #[must_use]
    pub(super) fn named(name: &str) -> Option<Slot> {
        SLOTS.iter().position(|slot| *slot == name).map(Slot)
    }

    #[must_use]
    pub(super) fn name(self) -> &'static str {
        SLOTS[self.0]
    }

    fn every() -> impl Iterator<Item = Slot> {
        (0..SLOTS.len()).map(Slot)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Prints {
    enrolled: Vec<Slot>,
    names: BTreeMap<String, String>,
}

impl Prints {
    #[must_use]
    pub(super) fn new(listed: &[String], names: BTreeMap<String, String>) -> Prints {
        let enrolled = Slot::every()
            .filter(|slot| listed.iter().any(|name| name == slot.name()))
            .collect();
        Prints { enrolled, names }
    }

    #[must_use]
    pub(super) fn slots(&self) -> &[Slot] {
        &self.enrolled
    }

    #[must_use]
    pub(super) fn len(&self) -> usize {
        self.enrolled.len()
    }

    #[must_use]
    pub(super) fn holds(&self, slot: Slot) -> bool {
        self.enrolled.contains(&slot)
    }

    #[must_use]
    pub(super) fn first_free(&self) -> Option<Slot> {
        Slot::every().find(|slot| !self.holds(*slot))
    }

    #[must_use]
    pub(super) fn default_name(&self, slot: Slot) -> String {
        let mut taken: Vec<String> = self
            .enrolled
            .iter()
            .filter(|other| **other != slot)
            .filter_map(|other| self.names.get(other.name()))
            .map(|name| name.to_lowercase())
            .collect();
        Slot::every()
            .filter(|other| {
                *other == slot || (self.holds(*other) && !self.names.contains_key(other.name()))
            })
            .find_map(|other| {
                let name = default_names()
                    .find(|name| !taken.contains(&name.to_lowercase()))
                    .expect("an endless run of default names has one no other print shows");
                if other == slot {
                    return Some(name);
                }
                taken.push(name.to_lowercase());
                None
            })
            .expect("the slot asked about is one of the unnamed slots walked")
    }

    #[must_use]
    pub(super) fn shown_name(&self, slot: Slot) -> String {
        self.names
            .get(slot.name())
            .cloned()
            .unwrap_or_else(|| self.default_name(slot))
    }

    #[must_use]
    pub(super) fn to_json(&self) -> Value {
        let rows: Vec<Value> = self
            .enrolled
            .iter()
            .map(|slot| {
                json!({
                    "slot": slot.name(),
                    "name": self.shown_name(*slot),
                    "named": self.names.contains_key(slot.name()),
                })
            })
            .collect();
        Value::Array(rows)
    }

    #[must_use]
    pub(super) fn suggestions(&self) -> Vec<&'static str> {
        let in_use: Vec<String> = self
            .enrolled
            .iter()
            .map(|slot| self.shown_name(*slot).to_lowercase())
            .collect();
        SUGGESTIONS
            .into_iter()
            .filter(|suggestion| !in_use.contains(&suggestion.to_lowercase()))
            .collect()
    }

    pub(super) fn checked_name(&self, slot: Slot, typed: &str) -> Result<Option<String>, CmdError> {
        if !self.holds(slot) {
            return Err(CmdError::not_found(format!(
                "no fingerprint in {}",
                slot.name()
            )));
        }
        let name = typed.trim();
        if name.is_empty() {
            return Ok(None);
        }
        if name.chars().count() > NAME_MOST_CHARACTERS {
            return Err(CmdError::bad_request(TOO_LONG.into()));
        }
        if name.chars().any(is_unshowable) {
            return Err(CmdError::bad_request(UNSHOWABLE.into()));
        }
        let wanted = name.to_lowercase();
        let taken = self
            .enrolled
            .iter()
            .filter(|other| **other != slot)
            .any(|other| self.shown_name(*other).to_lowercase() == wanted);
        if taken {
            return Err(CmdError::new(EXISTS, TAKEN.into()));
        }
        Ok(Some(name.to_string()))
    }

    #[must_use]
    pub(super) fn with_name(&self, slot: Slot, name: Option<String>) -> Prints {
        let mut named = self.clone();
        match name {
            Some(name) => named.names.insert(slot.name().to_string(), name),
            None => named.names.remove(slot.name()),
        };
        named
    }

    #[must_use]
    pub(super) fn with_enrolled(&self, slot: Slot) -> Prints {
        let mut grown = self.clone();
        if !grown.holds(slot) {
            grown.enrolled.push(slot);
            grown.enrolled.sort();
        }
        grown
    }

    #[must_use]
    pub(super) fn without(&self, gone: &[Slot]) -> Prints {
        let kept = |slot: &Slot| !gone.contains(slot);
        Prints {
            enrolled: self.enrolled.iter().copied().filter(kept).collect(),
            names: self
                .names
                .iter()
                .filter(|(slot, _)| Slot::named(slot).is_none_or(|slot| kept(&slot)))
                .map(|(slot, name)| (slot.clone(), name.clone()))
                .collect(),
        }
    }

    #[must_use]
    pub(super) fn names_a_gone_print(&self) -> bool {
        self.names
            .keys()
            .any(|slot| Slot::named(slot).is_none_or(|slot| !self.holds(slot)))
    }

    #[must_use]
    pub(super) fn with_names_of_enrolled_only(&self) -> Prints {
        Prints {
            enrolled: self.enrolled.clone(),
            names: self.stored_names().into_iter().collect(),
        }
    }

    #[must_use]
    pub(super) fn stored_names(&self) -> Vec<(String, String)> {
        self.enrolled
            .iter()
            .filter_map(|slot| {
                let name = self.names.get(slot.name())?;
                Some((slot.name().to_string(), name.clone()))
            })
            .collect()
    }
}

fn default_names() -> impl Iterator<Item = String> {
    (1..).map(|number: usize| format!("Fingerprint {number}"))
}

fn is_unshowable(character: char) -> bool {
    character.is_control()
        || TEXT_DIRECTION_EMBEDDINGS.contains(&character)
        || TEXT_DIRECTION_ISOLATES.contains(&character)
}

#[cfg(test)]
mod tests;
