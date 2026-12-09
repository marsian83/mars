use crate::modules::hypr::gesture::Gesture;
use crate::modules::hypr::key_combo::KeyCombo;

const SPELLED_OUT_KEYS_MAX: usize = 4;
const KEY_RANGE: &str = "…";

pub(super) struct Chord {
    pub(super) modifiers: Vec<String>,
    pub(super) keys: Vec<String>,
}

pub(super) fn member_range(combos: &[String]) -> Option<String> {
    let chords = folded_chords(chords_of(combos));
    chords.first().map(|chord| keys_cap(&chord.keys))
}

pub(super) fn chords_of(combos: &[String]) -> Vec<Chord> {
    combos.iter().filter_map(|combo| chord_of(combo)).collect()
}

pub(super) fn chord_of(combo: &str) -> Option<Chord> {
    if let Some(gesture) = Gesture::of(combo) {
        return Some(Chord {
            modifiers: gesture.held,
            keys: vec![gesture.motion],
        });
    }
    let combo = KeyCombo::from_config(combo)?;
    Some(Chord {
        modifiers: combo.modifiers,
        keys: vec![combo.key],
    })
}

pub(super) fn folded_chords(chords: Vec<Chord>) -> Vec<Chord> {
    let mut folded: Vec<Chord> = Vec::new();
    for chord in chords {
        match folded.iter_mut().find(|f| f.modifiers == chord.modifiers) {
            Some(same) => {
                for key in chord.keys {
                    if !same.keys.contains(&key) {
                        same.keys.push(key);
                    }
                }
            }
            None => folded.push(chord),
        }
    }
    folded
}

pub(super) fn caps_of(chords: Vec<Chord>) -> Vec<Vec<String>> {
    let mut caps: Vec<Vec<String>> = Vec::new();
    for chord in chords {
        let mut combo = chord.modifiers;
        combo.push(keys_cap(&chord.keys));
        if !caps.contains(&combo) {
            caps.push(combo);
        }
    }
    caps
}

pub(super) fn keys_cap(keys: &[String]) -> String {
    match keys {
        [first, .., last] if keys.len() > SPELLED_OUT_KEYS_MAX => {
            format!("{first}{KEY_RANGE}{last}")
        }
        _ => keys.join(" "),
    }
}
