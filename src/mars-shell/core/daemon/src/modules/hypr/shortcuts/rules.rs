use std::ops::RangeInclusive;

use super::Chord;
use super::keymap::Keymap;
use crate::modules::hypr::KeyCombo;
use crate::modules::hypr::bindings::{Registry, Shortcut};
use crate::modules::hypr::key_combo::{Combo, Modifier, Modifiers};

const NEEDS_MODIFIER: &str = "Add Super, or two of Ctrl, Alt and Shift, to this key.";
const LEAST_HELD_WITHOUT_SUPER: usize = 2;
const CONSOLE_FUNCTION_KEYS: RangeInclusive<u32> = 1..=12;
const DICTATION_HOLD: &str = "dictation.hold";
const ESCAPE_KEY: &str = "escape";
const SWITCH_TO_CONSOLE: &str = "Switch to a text console";
const DICTATION: &str = "Dictation";
const SWITCH_LAYOUT: &str = "Switch keyboard layout";
const UNNAMED_BIND: &str = "another shortcut";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Free,
    NeedsModifier,
    Kept { keys: String, by: String },
    Used { keys: String, by: String },
}

impl Verdict {
    #[must_use]
    pub(super) fn refusal(&self) -> Option<&'static str> {
        match self {
            Verdict::Free => None,
            Verdict::NeedsModifier => Some("needs_modifier"),
            Verdict::Kept { .. } => Some("kept"),
            Verdict::Used { .. } => Some("used"),
        }
    }

    #[must_use]
    pub(super) fn by(&self) -> Option<&str> {
        match self {
            Verdict::Free | Verdict::NeedsModifier => None,
            Verdict::Kept { by, .. } | Verdict::Used { by, .. } => Some(by.as_str()),
        }
    }

    #[must_use]
    pub(super) fn sentence(&self) -> Option<String> {
        match self {
            Verdict::Free => None,
            Verdict::NeedsModifier => Some(NEEDS_MODIFIER.to_string()),
            Verdict::Kept { keys, by } => Some(format!("{} is kept for {by}.", shown(keys))),
            Verdict::Used { keys, by } => Some(format!("{} is used by {by}.", shown(keys))),
        }
    }
}

fn shown(keys: &str) -> String {
    KeyCombo::from_config(keys).map_or_else(|| keys.to_string(), |combo| combo.shown())
}

enum Held {
    Exactly(Modifiers),
    Any,
}

struct Reserved {
    held: Held,
    key: String,
    by: &'static str,
}

impl Reserved {
    fn covers(&self, chord: Chord, keymap: &Keymap) -> bool {
        let held = match self.held {
            Held::Exactly(modifiers) => modifiers == chord.modifiers,
            Held::Any => true,
        };
        held && keymap.keycodes_of(&self.key).contains(&chord.keycode)
    }
}

fn copilot_trigger(registry: &Registry) -> Option<&str> {
    let hold = registry
        .shortcuts
        .iter()
        .find(|shortcut| shortcut.id.as_deref() == Some(DICTATION_HOLD))?;
    let combo = Combo::parsed(hold.keys.first()?)?;
    Some(combo.key)
}

fn reserved(
    registry: &Registry,
    layout_switch: &[&str],
    copilot_escape: Option<&str>,
) -> Vec<Reserved> {
    let consoles = CONSOLE_FUNCTION_KEYS.map(|number| Reserved {
        held: Held::Exactly(Modifiers::of(&[Modifier::Ctrl, Modifier::Alt])),
        key: format!("f{number}"),
        by: SWITCH_TO_CONSOLE,
    });
    let dictation = copilot_trigger(registry).map_or_else(Vec::new, |trigger| {
        let escapes = [Some(ESCAPE_KEY), copilot_escape]
            .into_iter()
            .flatten()
            .filter_map(Combo::parsed)
            .map(|escape| (Held::Exactly(escape.modifiers), escape.key));
        [(Held::Any, trigger)]
            .into_iter()
            .chain(escapes)
            .map(|(held, key)| Reserved {
                held,
                key: key.to_string(),
                by: DICTATION,
            })
            .collect()
    });
    let switch = layout_switch
        .iter()
        .filter_map(|combo| Combo::parsed(combo))
        .map(|combo| Reserved {
            held: Held::Exactly(combo.modifiers),
            key: combo.key.to_string(),
            by: SWITCH_LAYOUT,
        });
    consoles.chain(dictation).chain(switch).collect()
}

enum Asker<'a> {
    Shortcut(&'a str),
    Family(&'a str),
}

impl Asker<'_> {
    fn owns(&self, shortcut: &Shortcut) -> bool {
        match self {
            Asker::Shortcut(id) => shortcut.id.as_deref() == Some(*id),
            Asker::Family(family) => shortcut.family.as_deref() == Some(*family),
        }
    }
}

pub(super) struct Rules<'a> {
    registry: &'a Registry,
    keymap: &'a Keymap,
    reserved: Vec<Reserved>,
}

impl<'a> Rules<'a> {
    #[must_use]
    pub(super) fn new(
        registry: &'a Registry,
        keymap: &'a Keymap,
        layout_switch: &[&str],
        copilot_escape: Option<&str>,
    ) -> Self {
        Rules {
            registry,
            keymap,
            reserved: reserved(registry, layout_switch, copilot_escape),
        }
    }

    #[must_use]
    pub(super) fn verdict(&self, chord: Chord, id: &str) -> Verdict {
        self.verdict_as(chord, &Asker::Shortcut(id))
    }

    #[must_use]
    pub(super) fn family_verdict(&self, modifiers: Modifiers, family: &str) -> Verdict {
        let asker = Asker::Family(family);
        self.family_chords(modifiers, family)
            .into_iter()
            .map(|chord| self.verdict_as(chord, &asker))
            .find(|verdict| *verdict != Verdict::Free)
            .unwrap_or(Verdict::Free)
    }

    #[must_use]
    pub(super) fn spelling(&self, chord: Chord) -> String {
        let key = self
            .default_key_on(chord)
            .unwrap_or_else(|| self.keymap.name_of(chord.keycode));
        Combo {
            modifiers: chord.modifiers,
            key: &key,
        }
        .to_string()
    }

    #[must_use]
    pub(super) fn respelled(&self, combo: &str) -> String {
        self.chords_of(combo)
            .first()
            .map_or_else(|| combo.to_string(), |chord| self.spelling(*chord))
    }

    #[must_use]
    pub(super) fn chords_of(&self, config: &str) -> Vec<Chord> {
        let Some(combo) = Combo::parsed(config) else {
            return Vec::new();
        };
        self.keymap
            .keycodes_of(combo.key)
            .into_iter()
            .map(|keycode| Chord {
                modifiers: combo.modifiers,
                keycode,
            })
            .collect()
    }

    fn verdict_as(&self, chord: Chord, asker: &Asker<'_>) -> Verdict {
        if let Some(by) = self.kept_by(chord) {
            let keys = self.spelling(chord);
            return Verdict::Kept { keys, by };
        }
        if !self.has_enough_modifiers(chord) {
            return Verdict::NeedsModifier;
        }
        match self.used_by(chord, asker) {
            Some(by) => Verdict::Used {
                keys: self.spelling(chord),
                by,
            },
            None => Verdict::Free,
        }
    }

    fn has_enough_modifiers(&self, chord: Chord) -> bool {
        self.keymap.stands_alone(chord.keycode)
            || chord.modifiers.contains(Modifier::Super)
            || chord.modifiers.held().count() >= LEAST_HELD_WITHOUT_SUPER
    }

    fn kept_by(&self, chord: Chord) -> Option<String> {
        let kept_shortcut = self
            .registry
            .shortcuts
            .iter()
            .filter(|shortcut| shortcut.kept)
            .find(|shortcut| self.holds_any(&shortcut.keys, chord));
        if let Some(shortcut) = kept_shortcut {
            return Some(shortcut.description.clone());
        }
        self.reserved
            .iter()
            .find(|reserved| reserved.covers(chord, self.keymap))
            .map(|reserved| reserved.by.to_string())
    }

    fn used_by(&self, chord: Chord, asker: &Asker<'_>) -> Option<String> {
        let shortcut = self
            .registry
            .shortcuts
            .iter()
            .filter(|shortcut| !shortcut.pointer && !asker.owns(shortcut))
            .find(|shortcut| self.holds_any(&shortcut.keys, chord));
        if let Some(shortcut) = shortcut {
            return Some(shortcut.description.clone());
        }
        let (_, name) = self
            .registry
            .others
            .iter()
            .find(|(combo, _)| self.holds(combo, chord))?;
        let named = if name.is_empty() {
            UNNAMED_BIND
        } else {
            name.as_str()
        };
        Some(named.to_string())
    }

    fn family_chords(&self, modifiers: Modifiers, family: &str) -> Vec<Chord> {
        let member_defaults = self
            .registry
            .shortcuts
            .iter()
            .filter(|shortcut| shortcut.family.as_deref() == Some(family))
            .flat_map(|shortcut| &shortcut.defaults);
        member_defaults
            .filter_map(|combo| Combo::parsed(combo))
            .flat_map(|combo| self.keymap.keycodes_of(combo.key))
            .map(|keycode| Chord { modifiers, keycode })
            .collect()
    }

    fn default_key_on(&self, chord: Chord) -> Option<String> {
        let on_key: Vec<Combo<'_>> = self
            .registry
            .shortcuts
            .iter()
            .flat_map(|shortcut| &shortcut.defaults)
            .filter_map(|combo| Combo::parsed(combo))
            .filter(|combo| self.keymap.keycodes_of(combo.key).contains(&chord.keycode))
            .collect();
        let same_held = on_key
            .iter()
            .find(|combo| combo.modifiers == chord.modifiers);
        same_held
            .or(on_key.first())
            .map(|combo| combo.key.to_string())
    }

    fn holds_any(&self, combos: &[String], chord: Chord) -> bool {
        combos.iter().any(|combo| self.holds(combo, chord))
    }

    fn holds(&self, combo: &str, chord: Chord) -> bool {
        Combo::parsed(combo).is_some_and(|combo| {
            combo.modifiers == chord.modifiers
                && self.keymap.keycodes_of(combo.key).contains(&chord.keycode)
        })
    }
}

#[cfg(test)]
mod tests;
