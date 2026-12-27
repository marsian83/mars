use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::origin::LONGEST;
use crate::mailbox::CmdError;

const APPS_KEPT: usize = 500;
const LONGEST_S: u64 = 7 * 24 * 60 * 60;
const LEVEL: &str = "level";
const UNTIL: &str = "until";
const FOR_S: &str = "for_s";
const SOUND: &str = "sound";
const STAYS: &str = "stays";
const IN_QUIET: &str = "in_quiet";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Level {
    #[default]
    Show,
    Quiet,
    Off,
}

impl Level {
    const ALL: [Level; 3] = [Level::Show, Level::Quiet, Level::Off];

    fn name(self) -> &'static str {
        match self {
            Level::Show => "show",
            Level::Quiet => "quiet",
            Level::Off => "off",
        }
    }

    fn named(name: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|level| level.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Choice {
    pub(super) level: Level,
    until: Option<u64>,
    pub(super) sound: bool,
    pub(super) stays: bool,
    pub(super) in_quiet: bool,
}

impl Default for Choice {
    fn default() -> Choice {
        Choice {
            level: Level::Show,
            until: None,
            sound: true,
            stays: false,
            in_quiet: false,
        }
    }
}

impl Choice {
    fn saved(value: &Value) -> Option<Choice> {
        let usual = Choice::default();
        let flag = |key: &str, usual: bool| value[key].as_bool().unwrap_or(usual);
        Some(Choice {
            level: match value.get(LEVEL) {
                Some(level) => Level::named(level.as_str()?)?,
                None => usual.level,
            },
            until: value[UNTIL].as_u64(),
            sound: flag(SOUND, usual.sound),
            stays: flag(STAYS, usual.stays),
            in_quiet: flag(IN_QUIET, usual.in_quiet),
        })
    }

    #[must_use]
    pub(super) fn json(self) -> Value {
        json!({
            LEVEL: self.level.name(),
            UNTIL: self.until,
            SOUND: self.sound,
            STAYS: self.stays,
            IN_QUIET: self.in_quiet,
        })
    }

    fn at(self, now_s: u64) -> Choice {
        if self.until.is_none_or(|until| until > now_s) {
            return self;
        }
        Choice {
            level: Level::Show,
            until: None,
            ..self
        }
    }

    fn changed_by(self, args: &Value, now_s: u64) -> Result<Choice, CmdError> {
        let mut changed = self;
        if let Some(level) = args.get(LEVEL) {
            changed.level = level
                .as_str()
                .and_then(Level::named)
                .ok_or_else(|| CmdError::bad_request(format!("{LEVEL}: show, quiet or off")))?;
            changed.until = seconds_asked(args)?.map(|seconds| now_s.saturating_add(seconds));
        }
        if args.get(FOR_S).is_some() && (args.get(LEVEL).is_none() || changed.level == Level::Show)
        {
            return Err(CmdError::bad_request(format!(
                "{FOR_S}: only with {LEVEL} quiet or off"
            )));
        }
        for (key, flag) in [
            (SOUND, &mut changed.sound),
            (STAYS, &mut changed.stays),
            (IN_QUIET, &mut changed.in_quiet),
        ] {
            if let Some(asked) = args.get(key) {
                *flag = asked
                    .as_bool()
                    .ok_or_else(|| CmdError::bad_request(format!("{key}: true or false")))?;
            }
        }
        Ok(changed)
    }
}

pub(super) fn seconds_asked(args: &Value) -> Result<Option<u64>, CmdError> {
    let Some(asked) = args.get(FOR_S) else {
        return Ok(None);
    };
    asked
        .as_u64()
        .filter(|seconds| (1..=LONGEST_S).contains(seconds))
        .map(Some)
        .ok_or_else(|| CmdError::bad_request(format!("{FOR_S}: 1 to {LONGEST_S} seconds")))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Choices(BTreeMap<String, Choice>);

impl Choices {
    #[must_use]
    pub(super) fn saved(value: &Value) -> Choices {
        let apps = value.as_object().into_iter().flatten();
        Choices(
            apps.filter_map(|(key, saved)| Some((key.clone(), Choice::saved(saved)?)))
                .take(APPS_KEPT)
                .collect(),
        )
    }

    #[must_use]
    pub(super) fn json(&self) -> Value {
        let apps: Map<String, Value> = self
            .0
            .iter()
            .map(|(key, choice)| (key.clone(), choice.json()))
            .collect();
        Value::Object(apps)
    }

    #[must_use]
    pub(super) fn of(&self, key: &str) -> Choice {
        self.0.get(key).copied().unwrap_or_default()
    }

    #[must_use]
    pub(super) fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    pub(super) fn change(&mut self, key: &str, args: &Value, now_s: u64) -> Result<(), CmdError> {
        if key.is_empty() || key.chars().count() > LONGEST {
            return Err(CmdError::bad_request("key: an app's key".into()));
        }
        if ![LEVEL, SOUND, STAYS, IN_QUIET]
            .iter()
            .any(|name| args.get(name).is_some())
        {
            return Err(CmdError::bad_request(format!(
                "one or more of {LEVEL}, {SOUND}, {STAYS}, {IN_QUIET}"
            )));
        }
        let changed = self.of(key).changed_by(args, now_s)?;
        if changed == Choice::default() {
            self.0.remove(key);
            return Ok(());
        }
        if self.0.len() >= APPS_KEPT && !self.0.contains_key(key) {
            return Err(CmdError::new(
                "failed",
                "too many apps have a choice".into(),
            ));
        }
        self.0.insert(key.to_string(), changed);
        Ok(())
    }

    pub(super) fn end_timed(&mut self, now_s: u64) -> bool {
        if self.next_end().is_none_or(|end| end > now_s) {
            return false;
        }
        let before = self.0.clone();
        for choice in self.0.values_mut() {
            *choice = choice.at(now_s);
        }
        self.0.retain(|_, choice| *choice != Choice::default());
        self.0 != before
    }

    #[must_use]
    pub(super) fn next_end(&self) -> Option<u64> {
        self.0.values().filter_map(|choice| choice.until).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn chosen(key: &str, args: &Value) -> Choices {
        let mut choices = Choices::default();
        choices.change(key, args, NOW).expect("a choice");
        choices
    }

    #[test]
    fn a_timed_quiet_ends_and_leaves_the_other_choices() {
        let mut choices = chosen(
            "chat",
            &json!({"level": "quiet", "for_s": 3600, "sound": false}),
        );
        assert_eq!(choices.next_end(), Some(NOW + 3600));
        assert!(!choices.end_timed(NOW + 3599));
        assert_eq!(choices.of("chat").level, Level::Quiet);
        assert!(choices.end_timed(NOW + 9 * 3600), "slept through its end");
        assert_eq!(choices.of("chat").level, Level::Show);
        assert!(!choices.of("chat").sound);
        assert_eq!(choices.next_end(), None);
    }

    #[test]
    fn choices_read_back_as_saved_and_one_broken_app_loses_only_itself() {
        let choices = chosen("chat", &json!({"level": "off"}));
        assert_eq!(Choices::saved(&choices.json()), choices);
        let mut with_a_broken_one = choices.json();
        with_a_broken_one["other"] = json!({"level": "loud"});
        assert_eq!(Choices::saved(&with_a_broken_one), choices);
        assert_eq!(Choices::saved(&json!("nonsense")), Choices::default());
    }

    #[test]
    fn back_to_the_usual_is_no_choice_at_all() {
        let mut choices = chosen("chat", &json!({"level": "quiet"}));
        choices
            .change("chat", &json!({"level": "show"}), NOW)
            .expect("a choice");
        assert_eq!(choices, Choices::default());
    }

    #[test]
    fn a_choice_that_makes_no_sense_changes_nothing() {
        let mut choices = chosen("chat", &json!({"level": "quiet"}));
        let before = choices.clone();
        for wrong in [
            json!({}),
            json!({"level": "loud"}),
            json!({"sound": "yes"}),
            json!({"level": "quiet", "for_s": 0}),
            json!({"level": "quiet", "for_s": -60}),
            json!({"level": "quiet", "for_s": "an hour"}),
            json!({"level": "quiet", "for_s": LONGEST_S + 1}),
            json!({"level": "show", "for_s": 60}),
            json!({"sound": true, "for_s": 60}),
        ] {
            assert!(choices.change("chat", &wrong, NOW).is_err(), "{wrong}");
        }
        for key in [String::new(), "é".repeat(LONGEST + 1)] {
            let off = json!({"level": "off"});
            assert!(choices.change(&key, &off, NOW).is_err(), "{key}");
        }
        assert_eq!(choices, before);
    }

    #[test]
    fn the_file_cannot_grow_without_end() {
        let mut choices = Choices::default();
        for app in 0..APPS_KEPT {
            choices
                .change(&format!("name:{app}"), &json!({"level": "off"}), NOW)
                .expect("a choice");
        }
        assert!(
            choices
                .change("name:more", &json!({"level": "off"}), NOW)
                .is_err()
        );
        assert!(
            choices
                .change("name:1", &json!({"level": "quiet"}), NOW)
                .is_ok()
        );
    }
}
