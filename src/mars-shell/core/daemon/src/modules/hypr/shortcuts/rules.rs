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
mod tests {
    use super::*;
    use crate::modules::hypr::bindings::State;
    use crate::modules::hypr::key_combo::Modifier::{Alt, Ctrl, Shift, Super};
    use crate::modules::hypr::shortcuts::LayoutNames;

    const ESCAPE: u32 = 9;
    const DIGIT_ROW: RangeInclusive<u32> = 10..=19;
    const ONE: u32 = 10;
    const W: u32 = 25;
    const R: u32 = 27;
    const T: u32 = 28;
    const A: u32 = 38;
    const F: u32 = 41;
    const L: u32 = 46;
    const C: u32 = 54;
    const SLASH: u32 = 61;
    const SPACE: u32 = 65;
    const F1: u32 = 67;
    const F5: u32 = 71;
    const PRINT: u32 = 107;
    const COPILOT: u32 = 201;

    fn us() -> Keymap {
        Keymap::of(&LayoutNames {
            rules: "evdev".into(),
            model: "pc105".into(),
            layout: "us".into(),
            variant: String::new(),
            options: String::new(),
        })
        .expect("xkeyboard-config has the us layout")
    }

    fn shortcut(id: &str, description: &str, keys: &[&str], family: Option<&str>) -> Shortcut {
        let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
        Shortcut {
            id: Some(id.into()),
            group: "Windows".into(),
            description: description.into(),
            demo: String::new(),
            keys: keys.clone(),
            defaults: keys,
            state: State::Default,
            family: family.map(str::to_string),
            pointer: false,
            kept: false,
        }
    }

    fn workspace_family(family: &str, description: &str, held: &str) -> Vec<Shortcut> {
        DIGIT_ROW
            .map(|keycode| {
                shortcut(
                    &format!("{family}/{keycode}"),
                    description,
                    &[format!("{held}+code:{keycode}").as_str()],
                    Some(family),
                )
            })
            .collect()
    }

    fn registry() -> Registry {
        let mut apply_updates = shortcut(
            "shell.apply-updates",
            "Apply updates",
            &["SUPER+SHIFT+r"],
            None,
        );
        apply_updates.kept = true;
        let mut shortcuts = vec![
            shortcut("window.close", "Close window", &["SUPER+w"], None),
            shortcut("shell.keys", "Keyboard shortcuts", &["SUPER+slash"], None),
            apply_updates,
        ];
        shortcuts.extend(workspace_family("workspace.go", "Go to workspace", "SUPER"));
        shortcuts.extend(workspace_family(
            "workspace.move",
            "Move window to workspace",
            "SUPER+SHIFT",
        ));
        Registry {
            shortcuts,
            others: vec![("SUPER+ALT+l".into(), "Lock".into())],
        }
    }

    fn chord(held: &[Modifier], keycode: u32) -> Chord {
        Chord {
            modifiers: Modifiers::of(held),
            keycode,
        }
    }

    fn verdict(held: &[Modifier], keycode: u32) -> Verdict {
        let (registry, keymap) = (registry(), us());
        Rules::new(&registry, &keymap, &["ALT+space"], None)
            .verdict(chord(held, keycode), "window.close")
    }

    #[test]
    fn a_typing_key_needs_super_or_two_of_ctrl_alt_and_shift() {
        let refused: [(&[Modifier], u32); 4] = [(&[Ctrl], C), (&[Alt], F), (&[Shift], A), (&[], A)];
        for (held, keycode) in refused {
            assert_eq!(verdict(held, keycode), Verdict::NeedsModifier);
        }
        assert_eq!(
            Verdict::NeedsModifier.sentence().as_deref(),
            Some("Add Super, or two of Ctrl, Alt and Shift, to this key.")
        );
    }

    #[test]
    fn two_modifiers_or_a_key_that_stands_alone_is_enough() {
        assert_eq!(verdict(&[Ctrl, Alt], T), Verdict::Free);
        assert_eq!(verdict(&[Shift], F5), Verdict::Free);
        assert_eq!(verdict(&[], PRINT), Verdict::Free);
    }

    #[test]
    fn a_recorded_keycode_clashes_with_a_default_spelled_by_symbol() {
        let used = verdict(&[Super], SLASH);
        assert_eq!(
            used,
            Verdict::Used {
                keys: "SUPER+slash".into(),
                by: "Keyboard shortcuts".into()
            }
        );
        assert_eq!(
            used.sentence().as_deref(),
            Some("Super+/ is used by Keyboard shortcuts.")
        );
    }

    #[test]
    fn a_live_bind_without_an_id_clashes_by_its_name() {
        assert_eq!(verdict(&[Super, Alt], L).by(), Some("Lock"));
    }

    #[test]
    fn a_combo_the_shortcut_holds_is_not_a_clash() {
        assert_eq!(verdict(&[Super], W), Verdict::Free);
    }

    #[test]
    fn kept_combos_name_what_keeps_them() {
        let apply = verdict(&[Super, Shift], R);
        assert_eq!(
            apply.sentence().as_deref(),
            Some("Super+Shift+R is kept for Apply updates.")
        );
        assert_eq!(verdict(&[Ctrl, Alt], F1).by(), Some(SWITCH_TO_CONSOLE));
        assert_eq!(verdict(&[Alt], SPACE).by(), Some(SWITCH_LAYOUT));
        assert_eq!(verdict(&[Alt], SPACE).refusal(), Some("kept"));
    }

    #[test]
    fn the_copilot_key_is_kept_for_dictation_only_while_its_binds_name_it() {
        const OTHER_TRIGGER: u32 = 202;
        let keymap = us();
        let unbound = registry();
        let mut bound = registry();
        let mut hold = shortcut(DICTATION_HOLD, "Dictate", &["CTRL+SHIFT+code:202"], None);
        hold.kept = true;
        bound.shortcuts.push(hold);
        let holding = Rules::new(&bound, &keymap, &[], Some("CTRL+SHIFT+Escape"));
        let tapped = Rules::new(&bound, &keymap, &[], None);
        let off = Rules::new(&unbound, &keymap, &[], Some("CTRL+SHIFT+Escape"));
        let judged = |rules: &Rules<'_>, held: &[Modifier], keycode| {
            rules.verdict(chord(held, keycode), "window.close")
        };
        assert_eq!(
            judged(&holding, &[Super, Alt, Shift], OTHER_TRIGGER).by(),
            Some(DICTATION)
        );
        assert_eq!(
            judged(&holding, &[Ctrl, Shift], ESCAPE).by(),
            Some(DICTATION)
        );
        assert_eq!(judged(&holding, &[], ESCAPE).by(), Some(DICTATION));
        assert_eq!(judged(&holding, &[Super, Shift], ESCAPE), Verdict::Free);
        assert_eq!(
            judged(&holding, &[Super, Alt, Shift], COPILOT),
            Verdict::Free
        );
        assert_eq!(judged(&tapped, &[Ctrl, Shift], ESCAPE), Verdict::Free);
        assert_eq!(judged(&tapped, &[], ESCAPE).by(), Some(DICTATION));
        assert_eq!(judged(&off, &[Ctrl, Shift], ESCAPE), Verdict::Free);
        assert_eq!(
            judged(&off, &[Super, Alt, Shift], OTHER_TRIGGER),
            Verdict::Free
        );
    }

    #[test]
    fn a_family_is_checked_member_by_member() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Super, Shift]), "workspace.go"),
            Verdict::Used {
                keys: "SUPER+SHIFT+code:10".into(),
                by: "Move window to workspace".into()
            }
        );
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Ctrl, Alt]), "workspace.go"),
            Verdict::Free
        );
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Super]), "workspace.go"),
            Verdict::Free
        );
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Shift]), "workspace.go"),
            Verdict::NeedsModifier
        );
    }

    #[test]
    fn a_key_a_default_uses_keeps_that_spelling() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(
            rules.spelling(chord(&[Super, Shift], SLASH)),
            "SUPER+SHIFT+slash"
        );
        assert_eq!(rules.spelling(chord(&[Ctrl, Alt], ONE)), "CTRL+ALT+code:10");
        assert_eq!(rules.spelling(chord(&[Super], A)), "SUPER+a");
        assert_eq!(rules.spelling(chord(&[], PRINT)), "print");
    }

    #[test]
    fn a_stored_combo_is_respelled_the_way_its_key_is_named_now() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(rules.respelled("SUPER+ALT+1"), "SUPER+ALT+code:10");
        assert_eq!(rules.respelled("SUPER+code:61"), "SUPER+slash");
        assert_eq!(rules.respelled("SUPER+mouse:272"), "SUPER+mouse:272");
    }

    #[test]
    fn only_shortcuts_marked_kept_keep_their_combos() {
        let (mut registry, keymap) = (registry(), us());
        for shortcut in &mut registry.shortcuts {
            shortcut.kept = false;
        }
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(
            rules.verdict(chord(&[Super, Shift], R), "window.close"),
            Verdict::Used {
                keys: "SUPER+SHIFT+r".into(),
                by: "Apply updates".into()
            }
        );
    }
}
