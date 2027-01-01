use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::bridge::{self, BridgeError};
use super::look::{self, int};
use super::pause_ask::Ask;
use super::{Reader, Tag, now_s};
use crate::hub::Hub;

const NOTIFY: &str = "notify";
const PAUSE: &str = "PauseNotifications";
const DND_AS_SAVED: &str = "saved";
const PAUSED_FOR_MINUTES: u32 = 24 * 60;
const PAUSED_FOR_SECONDS: i64 = 24 * 3600;
const RENEWED_BEFORE_THE_END_SECONDS: i64 = 12 * 3600;
const RENEWED_AGAIN_AFTER_SECONDS: i64 = 10 * 60;
const RESUMED: u32 = 0;
const STILL_OURS_WITHIN_SECONDS: i64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ours {
    pub until: i64,
    pub seen: bool,
    pub given_up: bool,
}

impl Ours {
    fn made(now: i64) -> Ours {
        Ours {
            until: now + PAUSED_FOR_SECONDS,
            seen: false,
            given_up: false,
        }
    }

    fn observe(&mut self, paused_until: i64, now: i64) {
        if self.given_up {
            return;
        }
        if (paused_until - self.until).abs() <= STILL_OURS_WITHIN_SECONDS {
            self.seen = true;
            return;
        }
        let lapsed = now >= self.until - STILL_OURS_WITHIN_SECONDS;
        let changed_in_the_app = match paused_until {
            0 => self.seen && !lapsed,
            later if later > self.until => true,
            _ => self.seen,
        };
        self.given_up = changed_in_the_app;
    }

    fn renewal_at(&self) -> i64 {
        self.until - RENEWED_BEFORE_THE_END_SECONDS
    }
}

#[derive(Default)]
pub(super) struct Pauses {
    pub dnd: Option<bool>,
    pub remembered: BTreeMap<String, bool>,
    pub ours: BTreeMap<String, Ours>,
    pub ask: Option<Ask>,
    in_flight: BTreeSet<String>,
    resume_when_answered: BTreeSet<String>,
    not_renewed_before: BTreeMap<String, i64>,
    renew_at: Option<Instant>,
}

impl Pauses {
    pub(super) fn new(
        hub: &Hub,
        remembered: BTreeMap<String, bool>,
        ours: BTreeMap<String, Ours>,
    ) -> Pauses {
        Pauses {
            dnd: dnd_of(hub).map(|(on, _)| on),
            remembered,
            ours,
            ..Pauses::default()
        }
    }

    pub(super) fn next_due(&self) -> Option<Instant> {
        self.renew_at
    }

    pub(super) fn forget(&mut self, service: &str) {
        self.remembered.remove(service);
        self.ours.remove(service);
        self.in_flight.remove(service);
        self.resume_when_answered.remove(service);
        self.not_renewed_before.remove(service);
    }

    fn renewal_at(&self, service: &str) -> Option<i64> {
        let ours = self.ours.get(service).filter(|ours| !ours.given_up)?;
        let not_before = self.not_renewed_before.get(service).copied();
        Some(ours.renewal_at().max(not_before.unwrap_or_default()))
    }
}

fn dnd_of(hub: &Hub) -> Option<(bool, String)> {
    let notify = hub.published(NOTIFY)?;
    let on = notify["dnd"].as_bool().unwrap_or(false);
    let from = notify["dnd_from"].as_str().unwrap_or_default();
    Some((on, from.to_string()))
}

impl Reader {
    pub(super) fn pausing_services(&self) -> Vec<String> {
        self.connected_names()
            .into_iter()
            .filter(|name| look::app_of(name).pauses)
            .collect()
    }

    pub(super) fn notify_changed(&mut self) {
        self.publish_call();
        let Some((on, from)) = dnd_of(&self.ctx.hub) else {
            return;
        };
        if self.pauses.dnd.replace(on) == Some(on) {
            return;
        }
        if !on {
            self.close_pause_ask();
        } else if from != DND_AS_SAVED {
            self.pauses.ours.retain(|_, ours| !ours.given_up);
            self.ask_to_pause(&from);
        }
        self.settle_pauses();
    }

    fn paused_until(&self, service: &str) -> Option<i64> {
        let me = self.me_of(service)?;
        Some(int(me.get("paused_until")))
    }

    fn tell_pause(&mut self, service: &str, minutes: u32, renewed: Option<Ours>) {
        if bridge::gate(PAUSE, self.ctx.acting()).is_ok() {
            self.pauses.in_flight.insert(service.to_string());
        }
        let tag = Tag::Paused {
            service: service.to_string(),
            minutes,
            renewed,
        };
        self.ask(service, PAUSE, vec![minutes.into()], tag);
    }

    fn is_paused(&self, service: &str) -> bool {
        self.paused_until(service)
            .is_some_and(|until| until > now_s())
    }

    pub(super) fn pause_for_dnd(&mut self, service: &str) {
        if !self.is_paused(service) {
            self.pause_for_a_day(service, None);
        }
    }

    fn renew(&mut self, service: &str) {
        let renewed = self.pauses.ours.get(service).copied();
        let still_running = renewed.filter(|_| self.is_paused(service));
        self.pause_for_a_day(service, still_running);
    }

    fn pause_for_a_day(&mut self, service: &str, renewed: Option<Ours>) {
        self.tell_pause(service, PAUSED_FOR_MINUTES, renewed);
        self.pauses
            .ours
            .insert(service.to_string(), Ours::made(now_s()));
    }

    fn pause_failed(&mut self, service: &str, renewed: Option<Ours>) {
        let Some(ours) = self.pauses.ours.get_mut(service) else {
            return;
        };
        let Some(still_running) = renewed else {
            ours.given_up = true;
            return;
        };
        *ours = still_running;
        self.pauses
            .not_renewed_before
            .insert(service.to_string(), now_s() + RENEWED_AGAIN_AFTER_SECONDS);
    }

    pub(super) fn paused_answered(
        &mut self,
        service: &str,
        minutes: u32,
        renewed: Option<Ours>,
        answer: &Result<Value, BridgeError>,
    ) {
        self.pauses.in_flight.remove(service);
        if minutes == RESUMED {
            return;
        }
        if answer.is_err() {
            self.pause_failed(service, renewed);
        }
        if self.pauses.resume_when_answered.remove(service) {
            if answer.is_ok() || renewed.is_some() {
                self.tell_pause(service, RESUMED, None);
            }
            self.pauses.ours.remove(service);
        }
        self.settle_pauses();
        self.remember();
    }

    fn settled_ours(&self) -> Vec<String> {
        self.pauses
            .ours
            .keys()
            .filter(|s| !self.pauses.in_flight.contains(*s))
            .filter(|s| self.connected(s) && self.paused_until(s).is_some())
            .cloned()
            .collect()
    }

    fn observe_ours(&mut self, now: i64) -> bool {
        let mut changed = false;
        for service in self.settled_ours() {
            let paused_until = self.paused_until(&service).unwrap_or_default();
            let ours = self
                .pauses
                .ours
                .get_mut(&service)
                .expect("a settled pause is one of ours");
            let was = *ours;
            ours.observe(paused_until, now);
            changed |= *ours != was;
        }
        changed
    }

    pub(super) fn settle_pauses(&mut self) {
        let Some(dnd) = self.pauses.dnd else {
            return;
        };
        let now = now_s();
        let mut changed = self.observe_ours(now);
        changed |= if dnd {
            self.pause_the_remembered() | self.renew_due(now)
        } else {
            self.resume_ours()
        };
        self.pauses.renew_at = self.next_renewal(now);
        if changed {
            self.remember();
        }
    }

    fn pause_the_remembered(&mut self) -> bool {
        let due: Vec<String> = self
            .pausing_services()
            .into_iter()
            .filter(|s| self.pauses.remembered.get(s) == Some(&true))
            .filter(|s| !self.pauses.ours.contains_key(s))
            .collect();
        for service in &due {
            self.pause_for_dnd(service);
        }
        !due.is_empty()
    }

    fn renew_due(&mut self, now: i64) -> bool {
        let due: Vec<String> = self
            .settled_ours()
            .into_iter()
            .filter(|s| self.pauses.renewal_at(s).is_some_and(|at| now >= at))
            .collect();
        for service in &due {
            self.renew(service);
        }
        !due.is_empty()
    }

    fn next_renewal(&self, now: i64) -> Option<Instant> {
        if self.pauses.dnd != Some(true) {
            return None;
        }
        let soonest = self
            .settled_ours()
            .into_iter()
            .filter_map(|s| self.pauses.renewal_at(&s))
            .min()?;
        let wait = u64::try_from((soonest - now).max(0)).unwrap_or_default();
        Some(Instant::now() + Duration::from_secs(wait))
    }

    fn resume_ours(&mut self) -> bool {
        let services: Vec<String> = self.pauses.ours.keys().cloned().collect();
        let mut changed = false;
        for service in services {
            let given_up = self.pauses.ours[&service].given_up;
            if self.pauses.in_flight.contains(&service) {
                if !given_up {
                    self.pauses.resume_when_answered.insert(service);
                }
                continue;
            }
            let settled = self.connected(&service) && self.paused_until(&service).is_some();
            if !given_up && !settled {
                continue;
            }
            if !given_up {
                self.tell_pause(&service, RESUMED, None);
            }
            self.pauses.ours.remove(&service);
            changed = true;
        }
        changed
    }

    pub(super) fn renew_pauses_due(&mut self, now: Instant) {
        if self.pauses.renew_at.is_some_and(|at| at <= now) {
            self.settle_pauses();
        }
    }

    pub(super) fn forget_account(&mut self, service: &str) {
        self.pauses.forget(service);
        self.watching.forget(service);
        self.own.forget(service);
        self.forget_place(service);
        self.hidden_in_all.remove(service);
        self.remember();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_763_470_800;

    fn ours() -> Ours {
        Ours::made(NOW)
    }

    #[test]
    fn a_pause_not_shown_yet_is_still_ours() {
        let mut pause = ours();
        pause.observe(0, NOW + 1);
        pause.observe(NOW - 600, NOW + 1);
        assert!(!pause.given_up && !pause.seen);
        pause.observe(pause.until + 2, NOW + 2);
        assert!(pause.seen && !pause.given_up);
    }

    #[test]
    fn a_lapsed_pause_stays_ours_and_a_resumed_one_does_not() {
        let mut lapsed = ours();
        lapsed.observe(lapsed.until, NOW);
        lapsed.observe(0, lapsed.until);
        assert!(!lapsed.given_up);
        let mut resumed = ours();
        resumed.observe(resumed.until, NOW);
        resumed.observe(0, NOW + 60);
        assert!(resumed.given_up);
        let mut longer = ours();
        longer.observe(longer.until + 3600, NOW);
        assert!(longer.given_up);
        let mut shorter = ours();
        shorter.observe(shorter.until, NOW);
        shorter.observe(NOW + 1800, NOW + 10);
        assert!(shorter.given_up);
    }

    #[test]
    fn a_pause_is_renewed_half_way() {
        assert_eq!(ours().renewal_at(), NOW + 12 * 3600);
    }
}
