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
mod tests {
    use super::*;
    use crate::modules::hypr::shortcuts::LayoutNames;
    use crate::modules::hypr::shortcuts::keymap::Keymap;
    use crate::modules::hypr::shortcuts::store::Run;

    const Q: u32 = 24;
    const W: u32 = 25;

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

    fn registry() -> Registry {
        let mut drag = shortcut(
            "window.drag-move",
            "Move window",
            &["SUPER+mouse:272"],
            None,
        );
        drag.pointer = true;
        let mut added = shortcut("mine.1", "Music", &["SUPER+ALT+m"], None);
        added.state = State::Added;
        let mut apply_updates = shortcut(
            "shell.apply-updates",
            "Apply updates",
            &["SUPER+SHIFT+r"],
            None,
        );
        apply_updates.kept = true;
        Registry {
            shortcuts: vec![
                shortcut("window.close", "Close window", &["SUPER+w"], None),
                apply_updates,
                shortcut(
                    "workspace.go/1",
                    "Go to workspace 1",
                    &["SUPER+code:10"],
                    Some("workspace.go"),
                ),
                drag,
                added,
            ],
            others: Vec::new(),
        }
    }

    fn edit(edit: Edit, mine: &mut Mine) -> Result<Option<String>, CmdError> {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        edited(edit, mine, &registry, &rules)
    }

    fn set_keys(id: &str, keys: &[&str]) -> Edit {
        Edit::Set {
            id: id.into(),
            change: Change::Keys(keys.iter().map(|key| (*key).to_string()).collect()),
        }
    }

    fn refusal(edit_asked: Edit) -> String {
        edit(edit_asked, &mut Mine::default()).unwrap_err().msg
    }

    #[test]
    fn a_free_combo_is_written_in_the_keymaps_spelling() {
        let mut mine = Mine::default();
        edit(set_keys("window.close", &["SUPER+Q"]), &mut mine).unwrap();
        assert_eq!(mine.keys["window.close"], vec!["SUPER+q".to_string()]);
        edit(set_keys("window.close", &[]), &mut mine).unwrap();
        assert!(mine.keys["window.close"].is_empty());
    }

    #[test]
    fn a_taken_combo_is_refused_with_the_sentence() {
        assert_eq!(
            refusal(set_keys("window.close", &["SUPER+SHIFT+r"])),
            "Super+Shift+R is kept for Apply updates."
        );
        assert_eq!(
            refusal(set_keys("window.close", &["CTRL+q"])),
            "Add Super, or two of Ctrl, Alt and Shift, to this key."
        );
    }

    #[test]
    fn only_editable_ids_are_changed_and_only_in_their_own_way() {
        for id in [
            "shell.apply-updates",
            "window.drag-move",
            "workspace.go/1",
            "no.such",
            "mine.1",
        ] {
            let mut mine = Mine::default();
            assert!(edit(set_keys(id, &["SUPER+q"]), &mut mine).is_err(), "{id}");
            assert_eq!(mine, Mine::default(), "{id}");
        }
        assert!(edit(set_keys("workspace.go", &["SUPER+q"]), &mut Mine::default()).is_err());
        let modifiers = Edit::Set {
            id: "window.close".into(),
            change: Change::Modifiers("CTRL".parse().unwrap()),
        };
        assert!(edit(modifiers, &mut Mine::default()).is_err());
    }

    #[test]
    fn a_family_takes_new_modifiers() {
        let mut mine = Mine::default();
        let held = "CTRL+ALT".parse().unwrap();
        edit(
            Edit::Set {
                id: "workspace.go".into(),
                change: Change::Modifiers(held),
            },
            &mut mine,
        )
        .unwrap();
        assert_eq!(mine.modifiers["workspace.go"], "CTRL+ALT");
    }

    #[test]
    fn an_added_shortcut_gets_an_id_and_can_be_replaced_and_removed() {
        let mut mine = Mine::default();
        let wanted = |name: &str| Wanted {
            name: name.into(),
            run: Run::App("spotify".into()),
            keys: vec!["SUPER+ALT+n".into()],
        };
        let id = edit(
            Edit::Add {
                id: None,
                wanted: wanted("Music"),
            },
            &mut mine,
        )
        .unwrap();
        assert_eq!(id.as_deref(), Some("mine.1"));
        edit(
            Edit::Add {
                id: Some("mine.1".into()),
                wanted: wanted("Songs"),
            },
            &mut mine,
        )
        .unwrap();
        assert_eq!(mine.added("mine.1").unwrap().name, "Songs");
        edit(
            Edit::Remove {
                id: "mine.1".into(),
            },
            &mut mine,
        )
        .unwrap();
        assert!(mine.added.is_empty());
        assert!(
            edit(
                Edit::Remove {
                    id: "mine.1".into()
                },
                &mut mine
            )
            .is_err()
        );
    }

    #[test]
    fn stored_combos_are_respelled_by_key_and_kept_once() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        let mut mine = Mine::default();
        mine.set_keys(
            "window.close",
            vec![
                "SUPER+ALT+1".into(),
                "SUPER+ALT+code:10".into(),
                "SUPER+Q".into(),
            ],
        );
        mine.add("Music".into(), vec!["SUPER+1".into()], Run::App("a".into()));
        respell(&mut mine, &rules);
        assert_eq!(
            mine.keys["window.close"],
            vec!["SUPER+ALT+code:10".to_string(), "SUPER+q".to_string()]
        );
        assert_eq!(mine.added[0].keys, vec!["SUPER+code:10".to_string()]);
    }

    #[test]
    fn a_new_shortcut_is_named_and_judged_without_an_owner() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        let chord = Chord {
            modifiers: "SUPER".parse().unwrap(),
            keycode: W,
        };
        let new = named(&registry, &rules, None, chord).unwrap();
        assert_eq!(new["refused"], "used");
        assert_eq!(new["by"], "Close window");
        let own = named(&registry, &rules, Some("window.close"), chord).unwrap();
        assert_eq!(own["refused"], Value::Null);
        assert_eq!(own["keys"], "SUPER+w");
        assert_eq!(own["caps"], json!(["Super", "W"]));
        let free = named(
            &registry,
            &rules,
            None,
            Chord {
                keycode: Q,
                ..chord
            },
        )
        .unwrap();
        assert_eq!(free["keys"], "SUPER+q");
    }
}
