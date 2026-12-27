use std::collections::BTreeMap;
use std::mem;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::holds::Hold;

const QUIET_IS_OVER_AFTER: Duration = Duration::from_secs(5);
const PILL_ICON: &str = "preferences-system-notifications-symbolic";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EndedBy {
    Hand,
    Itself,
}

#[derive(Clone, Copy, Debug)]
struct JustEnded {
    settles_at: Instant,
    by: EndedBy,
}

#[derive(Default)]
pub(super) struct Unseen {
    waiting: BTreeMap<u32, Hold>,
    missed: BTreeMap<u32, Hold>,
    just_ended: Option<JustEnded>,
}

impl Unseen {
    pub(super) fn held(&mut self, id: u32, hold: Hold) {
        if !self.missed.contains_key(&id) {
            self.waiting.entry(id).or_insert(hold);
        }
    }

    pub(super) fn gone(&mut self, id: u32) -> bool {
        let waited = self.waiting.remove(&id).is_some();
        self.missed.remove(&id).is_some() || waited
    }

    pub(super) fn all_seen(&mut self) {
        self.waiting.clear();
        self.missed.clear();
    }

    pub(super) fn quiet(&mut self) {
        self.just_ended = None;
    }

    pub(super) fn quiet_ended(&mut self, by: EndedBy, now: Instant) {
        self.just_ended = Some(JustEnded {
            settles_at: now + QUIET_IS_OVER_AFTER,
            by,
        });
    }

    #[must_use]
    pub(super) fn settles_at(&self) -> Option<Instant> {
        self.just_ended.map(|ended| ended.settles_at)
    }

    pub(super) fn settle(&mut self, now: Instant) -> Option<Vec<String>> {
        let ended = self.just_ended.filter(|ended| ended.settles_at <= now)?;
        self.just_ended = None;
        let new = mem::take(&mut self.waiting);
        let pill = (ended.by == EndedBy::Itself && !new.is_empty())
            .then(|| vec!["show".into(), PILL_ICON.into(), words(&new)]);
        self.missed.extend(new);
        pill
    }

    #[must_use]
    pub(super) fn waiting(&self) -> usize {
        self.waiting.len()
    }

    #[must_use]
    pub(super) fn missed(&self) -> Value {
        if self.missed.is_empty() {
            return Value::Null;
        }
        json!({
            "count": self.missed.len(),
            "hold": only_hold(&self.missed).map(Hold::name),
            "text": words(&self.missed),
        })
    }
}

fn only_hold(notes: &BTreeMap<u32, Hold>) -> Option<Hold> {
    let first = notes.values().next()?;
    notes.values().all(|hold| hold == first).then_some(*first)
}

fn words(notes: &BTreeMap<u32, Hold>) -> String {
    let count = match notes.len() {
        1 => "1 notification".to_string(),
        many => format!("{many} notifications"),
    };
    match only_hold(notes) {
        Some(hold) => format!("{count} {}", hold.during()),
        None => format!("{count} while it was quiet"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A_SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn ten_switches_away_from_a_game_say_it_once_and_count_each_note_once() {
        let mut now = Instant::now();
        let mut unseen = Unseen::default();
        let mut said = Vec::new();
        for turn in 0..10 {
            unseen.quiet();
            unseen.held(turn, Hold::Game);
            unseen.held(0, Hold::Game);
            now += A_SECOND;
            unseen.quiet_ended(EndedBy::Itself, now);
            now += A_SECOND;
            said.extend(unseen.settle(now));
        }
        assert_eq!(said, Vec::<Vec<String>>::new());
        said.extend(unseen.settle(now + QUIET_IS_OVER_AFTER));
        assert_eq!(
            said,
            [["show", PILL_ICON, "10 notifications while you played"]]
        );
        assert_eq!(
            unseen.missed(),
            json!({"count": 10, "hold": "game", "text": "10 notifications while you played"})
        );
        unseen.quiet();
        unseen.quiet_ended(EndedBy::Itself, now);
        assert_eq!(
            unseen.settle(now + QUIET_IS_OVER_AFTER),
            None,
            "nothing new"
        );
    }

    #[test]
    fn ended_by_hand_it_says_nothing_and_the_panel_still_does() {
        let now = Instant::now();
        let mut unseen = Unseen::default();
        unseen.held(1, Hold::DoNotDisturb);
        unseen.quiet_ended(EndedBy::Hand, now);
        assert_eq!(unseen.settle(now + QUIET_IS_OVER_AFTER), None);
        assert_eq!(
            unseen.missed(),
            json!({"count": 1, "hold": "dnd", "text": "1 notification during Do Not Disturb"})
        );
        unseen.all_seen();
        assert_eq!(unseen.missed(), Value::Null);
    }

    #[test]
    fn notes_from_two_quiet_times_are_not_put_down_to_one() {
        let now = Instant::now();
        let mut unseen = Unseen::default();
        unseen.held(1, Hold::Sharing);
        unseen.held(2, Hold::Night);
        unseen.quiet_ended(EndedBy::Itself, now);
        let pill = unseen.settle(now + QUIET_IS_OVER_AFTER).expect("said");
        assert_eq!(pill[2], "2 notifications while it was quiet");
        assert_eq!(unseen.missed()["hold"], Value::Null);
    }

    #[test]
    fn a_note_taken_back_was_not_missed() {
        let now = Instant::now();
        let mut unseen = Unseen::default();
        unseen.held(1, Hold::Sharing);
        unseen.gone(1);
        unseen.quiet_ended(EndedBy::Itself, now);
        assert_eq!(unseen.settle(now + QUIET_IS_OVER_AFTER), None);
        assert_eq!(unseen.missed(), Value::Null);
    }
}
