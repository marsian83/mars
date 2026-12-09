use serde_json::{Value, json};

use super::Chord;
use super::ask::{Change, Edit, Reset, Wanted};
use super::limits::MOST_ADDED;
use super::rules::{Rules, Verdict};
use super::store::Mine;
use crate::mailbox::CmdError;
use crate::modules::hypr::KeyCombo;
use crate::modules::hypr::bindings::{Registry, Shortcut, State};

const NO_SHORTCUT_YET: &str = "";
const NUMBERS_USED_UP: &str =
    "No more shortcuts can be added: shortcuts.toml has used up every number.";

#[derive(Clone, Copy)]
enum Target<'a> {
    One(&'a str),
    Family(&'a str),
    Added(&'a str),
}

impl<'a> Target<'a> {
    fn of(registry: &Registry, id: &'a str) -> Result<Target<'a>, CmdError> {
        let in_family = |shortcut: &Shortcut| shortcut.family.as_deref() == Some(id);
        if registry.shortcuts.iter().any(in_family) {
            return Ok(Target::Family(id));
        }
        let shortcut = registry
            .shortcuts
            .iter()
            .find(|shortcut| shortcut.id.as_deref() == Some(id))
            .ok_or_else(|| CmdError::bad_request(format!("No shortcut has the id {id}.")))?;
        let refused = |why: &str| {
            Err(CmdError::bad_request(format!(
                "{} {why}",
                shortcut.description
            )))
        };
        if shortcut.kept {
            return refused("is kept as it is.");
        }
        if shortcut.pointer {
            return refused("is a gesture or a mouse drag, which can't be changed here.");
        }
        if let Some(family) = &shortcut.family {
            return refused(&format!("changes with {family}: change its modifiers."));
        }
        if shortcut.state == State::Added {
            return Ok(Target::Added(id));
        }
        Ok(Target::One(id))
    }
}

pub(super) fn named(
    registry: &Registry,
    rules: &Rules<'_>,
    id: Option<&str>,
    chord: Chord,
) -> Result<Value, CmdError> {
    let target = id.map(|id| Target::of(registry, id)).transpose()?;
    let (keys, caps, verdict) = match target {
        Some(Target::Family(family)) => (
            chord.modifiers.to_string(),
            chord.modifiers.caps(),
            rules.family_verdict(chord.modifiers, family),
        ),
        Some(Target::One(id) | Target::Added(id)) => {
            let keys = rules.spelling(chord);
            (keys.clone(), key_caps(&keys), rules.verdict(chord, id))
        }
        None => {
            let keys = rules.spelling(chord);
            (
                keys.clone(),
                key_caps(&keys),
                rules.verdict(chord, NO_SHORTCUT_YET),
            )
        }
    };
    Ok(json!({
        "keys": keys,
        "caps": caps,
        "refused": verdict.refusal(),
        "by": verdict.by(),
        "sentence": verdict.sentence(),
    }))
}

fn key_caps(keys: &str) -> Vec<String> {
    let Some(combo) = KeyCombo::from_config(keys) else {
        return vec![keys.to_string()];
    };
    let mut caps = combo.modifiers;
    caps.push(combo.key);
    caps
}

pub(super) fn edited(
    edit: Edit,
    mine: &mut Mine,
    registry: &Registry,
    rules: &Rules<'_>,
) -> Result<Option<String>, CmdError> {
    match edit {
        Edit::Set { id, change } => {
            set(mine, rules, Target::of(registry, &id)?, &change)?;
            Ok(None)
        }
        Edit::Add { id, wanted } => added(mine, rules, id.as_deref(), wanted).map(Some),
        Edit::Remove { id } if mine.remove_added(&id) => Ok(None),
        Edit::Remove { id } => Err(CmdError::bad_request(format!(
            "No added shortcut has the id {id}."
        ))),
        Edit::Reset(Reset::One(id)) => {
            reset(mine, Target::of(registry, &id)?)?;
            Ok(None)
        }
        Edit::Reset(Reset::All) => {
            mine.reset_all();
            Ok(None)
        }
    }
}

pub(super) fn respell(mine: &mut Mine, rules: &Rules<'_>) {
    for combos in mine.keys.values_mut() {
        respell_each(combos, rules);
    }
    for one in &mut mine.added {
        respell_each(&mut one.keys, rules);
    }
}

fn respell_each(combos: &mut Vec<String>, rules: &Rules<'_>) {
    let respelled: Vec<String> = combos.iter().map(|combo| rules.respelled(combo)).collect();
    combos.clear();
    for combo in respelled {
        if !combos.contains(&combo) {
            combos.push(combo);
        }
    }
}

fn set(
    mine: &mut Mine,
    rules: &Rules<'_>,
    target: Target<'_>,
    change: &Change,
) -> Result<(), CmdError> {
    match (target, change) {
        (Target::One(id), Change::Keys(keys)) => {
            let keys = spelled_if_free(rules, keys, id)?;
            mine.set_keys(id, keys);
            Ok(())
        }
        (Target::Family(family), Change::Modifiers(modifiers)) => {
            free_or_refused(&rules.family_verdict(*modifiers, family))?;
            mine.set_modifiers(family, modifiers.to_string());
            Ok(())
        }
        (Target::Family(family), Change::Keys(_)) => Err(CmdError::bad_request(format!(
            "{family} is a family of shortcuts: give its modifiers."
        ))),
        (Target::One(id) | Target::Added(id), Change::Modifiers(_)) => Err(CmdError::bad_request(
            format!("{id} isn't a family: give its keys."),
        )),
        (Target::Added(id), Change::Keys(_)) => Err(CmdError::bad_request(format!(
            "{id} is an added shortcut: change it with hypr.shortcut_add."
        ))),
    }
}

fn reset(mine: &mut Mine, target: Target<'_>) -> Result<(), CmdError> {
    match target {
        Target::One(id) | Target::Family(id) => {
            mine.reset(id);
            Ok(())
        }
        Target::Added(id) => Err(CmdError::bad_request(format!(
            "{id} is an added shortcut: it has no default to go back to."
        ))),
    }
}

fn added(
    mine: &mut Mine,
    rules: &Rules<'_>,
    id: Option<&str>,
    wanted: Wanted,
) -> Result<String, CmdError> {
    let keys = spelled_if_free(rules, &wanted.keys, id.unwrap_or(NO_SHORTCUT_YET))?;
    let Some(id) = id else {
        if mine.added.len() >= MOST_ADDED {
            return Err(CmdError::bad_request(format!(
                "There can be at most {MOST_ADDED} added shortcuts."
            )));
        }
        let Some(added) = mine.add(wanted.name, keys, wanted.run) else {
            return Err(CmdError::bad_request(NUMBERS_USED_UP.into()));
        };
        return Ok(added);
    };
    if mine.replace_added(id, wanted.name, keys, wanted.run) {
        Ok(id.to_string())
    } else {
        Err(CmdError::bad_request(format!(
            "No added shortcut has the id {id}."
        )))
    }
}

fn spelled_if_free(rules: &Rules<'_>, keys: &[String], id: &str) -> Result<Vec<String>, CmdError> {
    keys.iter()
        .map(|combo| spelled_one_if_free(rules, combo, id))
        .collect()
}

fn spelled_one_if_free(rules: &Rules<'_>, combo: &str, id: &str) -> Result<String, CmdError> {
    let chords = rules.chords_of(combo);
    let Some(first) = chords.first() else {
        return Err(CmdError::bad_request(format!(
            "{combo} isn't a key on this keyboard."
        )));
    };
    for chord in &chords {
        free_or_refused(&rules.verdict(*chord, id))?;
    }
    Ok(rules.spelling(*first))
}

fn free_or_refused(verdict: &Verdict) -> Result<(), CmdError> {
    match verdict.sentence() {
        Some(sentence) => Err(CmdError::bad_request(sentence)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
