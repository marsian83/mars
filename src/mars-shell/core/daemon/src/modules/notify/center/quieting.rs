use std::mem;
use std::time::Instant;

use jiff::Zoned;
use serde_json::Value;

use super::super::holds::{Game, Hold, Holds, Screens};
use super::super::note::Note;
use super::super::rules::Passage;
use super::super::saved::Saved;
use super::super::unseen::EndedBy;
use super::{Center, Out};
use crate::mailbox::CmdError;

const DND_ON_ICON: &str = "notifications-disabled-symbolic";
const DND_OFF_ICON: &str = "preferences-system-notifications-symbolic";

fn takes_toasts_down(hold: Hold) -> bool {
    hold == Hold::DoNotDisturb || hold.others_see_the_screen()
}

fn whole_second(now: &Zoned) -> u64 {
    u64::try_from(now.timestamp().as_second()).unwrap_or_default()
}

fn dnd_pill(on: bool) -> Out {
    let (icon, text) = if on {
        (DND_ON_ICON, "Do Not Disturb On")
    } else {
        (DND_OFF_ICON, "Do Not Disturb Off")
    };
    Out::OsdWords(vec!["show".into(), icon.into(), text.into()])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct QuietBefore {
    active: Vec<Hold>,
    others_see: bool,
}

impl QuietBefore {
    #[must_use]
    pub(super) fn of(holds: &Holds) -> QuietBefore {
        QuietBefore {
            active: holds.active(),
            others_see: holds.others_see_the_screen(),
        }
    }
}

impl Center {
    #[must_use]
    pub(in super::super) fn saved(&self) -> Saved {
        Saved {
            dnd: self.rules.holds.dnd,
            dnd_until: self.dnd_until,
            dnd_for: self.dnd_for,
            night_off_until: self.rules.holds.night_off_until(),
            choices: self.rules.choices.clone(),
        }
    }

    pub(in super::super) fn set_dnd(
        &mut self,
        on: bool,
        until: Option<u64>,
        now: Instant,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        self.rules.holds.dnd = on;
        self.dnd_until = until.filter(|_| on);
        if !on {
            self.rules.holds.end_this_night();
        }
        out.push(Out::Save);
        self.quiet_may_have_changed(EndedBy::Hand, now, &mut out);
        if !self.panel_open {
            out.push(dnd_pill(on));
        }
        out
    }

    pub(in super::super) fn turn_off_for_now(&mut self, now: Instant) -> Vec<Out> {
        let mut out = vec![Out::Save];
        self.rules.holds.turn_off_for_now();
        self.quiet_may_have_changed(EndedBy::Hand, now, &mut out);
        out
    }

    pub(in super::super) fn follow(
        &mut self,
        screens: Screens,
        game: Game,
        now: Instant,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        self.rules.holds.follow(screens, game);
        self.quiet_may_have_changed(EndedBy::Itself, now, &mut out);
        out
    }

    pub(in super::super) fn quiet_times_changed(&mut self, now: Instant) -> Vec<Out> {
        let mut out = vec![Out::Save];
        self.quiet_may_have_changed(EndedBy::Hand, now, &mut out);
        out
    }

    pub(in super::super) fn tell_time(&mut self, wall: &Zoned, now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        let now_s = whole_second(wall);
        if self.rules.holds.tell_time(wall) {
            out.push(Out::Save);
        }
        if self.rules.choices.end_timed(now_s) {
            out.push(Out::Save);
        }
        let dnd_ended = self.dnd_until.is_some_and(|until| until <= now_s);
        if dnd_ended {
            self.rules.holds.dnd = false;
            self.dnd_until = None;
            out.push(Out::Save);
        }
        self.quiet_may_have_changed(EndedBy::Itself, now, &mut out);
        if dnd_ended && self.unseen.waiting() == 0 && self.may_say_so() {
            out.push(dnd_pill(false));
        }
        out
    }

    #[must_use]
    pub(in super::super) fn next_wall_change(&self, wall: &Zoned) -> Option<u64> {
        let holds = &self.rules.holds;
        let night_starts = holds
            .night
            .next_start(wall)
            .and_then(|start| u64::try_from(start.as_second()).ok());
        [
            self.dnd_until,
            self.rules.choices.next_end(),
            holds.night_ends(),
            night_starts,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub(in super::super) fn choose(
        &mut self,
        key: &str,
        choice: &Value,
        wall: &Zoned,
    ) -> Result<Vec<Out>, CmdError> {
        self.rules.choices.change(key, choice, whole_second(wall))?;
        let mut out = vec![Out::Save];
        self.toasts_follow_the_rules(|note| note.origin.key() == key, &mut out);
        Ok(out)
    }

    pub(in super::super) fn settle_quiet(&mut self, now: Instant) -> Vec<Out> {
        match self.unseen.settle(now) {
            Some(words) if self.may_say_so() => vec![Out::OsdWords(words)],
            _ => Vec::new(),
        }
    }

    fn may_say_so(&self) -> bool {
        !self.panel_open && self.arrived_while_locked.is_none()
    }

    fn quiet_may_have_changed(&mut self, by: EndedBy, now: Instant, out: &mut Vec<Out>) {
        let quiet = QuietBefore::of(&self.rules.holds);
        if quiet == self.quiet_before {
            return;
        }
        let before = mem::replace(&mut self.quiet_before, quiet);
        let active = self.quiet_before.active.clone();
        let clearing = |holds: &[Hold]| -> Vec<Hold> {
            holds
                .iter()
                .copied()
                .filter(|hold| takes_toasts_down(*hold))
                .collect()
        };
        if clearing(&active) != clearing(&before.active)
            || self.quiet_before.others_see != before.others_see
        {
            self.toasts_follow_the_rules(|_| true, out);
        }
        if active == before.active {
            return;
        }
        if active.is_empty() {
            self.unseen.quiet_ended(by, now);
        } else {
            self.unseen.quiet();
        }
    }

    fn toasts_follow_the_rules(&mut self, which: impl Fn(&Note) -> bool, out: &mut Vec<Out>) {
        let shown: Vec<(u32, Passage)> = self
            .toasts
            .oldest_first()
            .filter(|note| which(note))
            .map(|note| (note.id, self.rules.passage(&note.origin)))
            .collect();
        for (id, passage) in shown {
            match passage {
                Passage::Shown(manner) => {
                    self.toasts.show_words(id, !manner.without_its_words);
                }
                Passage::Dropped | Passage::OnlyListed | Passage::Held(_) => self.expire(id, out),
            }
        }
    }
}

#[cfg(test)]
mod tests;
