use std::collections::BTreeMap;
use std::time::Duration;

use super::limits::LINKS_SETTLE;
use super::limits::NETWORK_SETTLE;
use super::limits::RETRY_MAX;
use super::limits::RETRY_MIN;
use super::network::Network;
use super::network::Traffic;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Job {
    Start,
    Check,
    Network,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Routes {
    Settled,
    Check,
    Suspect,
}

#[derive(Clone, Debug)]
pub(super) struct Counters {
    pub(super) name: String,
    pub(super) since: f64,
    pub(super) traffic: Traffic,
}

pub(crate) struct Keeper {
    pub(super) due: BTreeMap<Job, f64>,
    pub(super) ssid: Option<String>,
    pub(super) up: Option<String>,
    pub(super) dropped_at: Option<f64>,
    pub(super) retry_at: f64,
    pub(super) backoff: Duration,
    pub(super) counters: Option<Counters>,
    pub(super) silent_told: bool,
    pub(super) routes: Routes,
    pub(super) exit_lookup_wanted: bool,
}

impl Keeper {
    pub(crate) fn new(mono: f64, ssid: Option<String>) -> Keeper {
        Keeper {
            due: BTreeMap::from([(Job::Start, mono)]),
            ssid,
            up: None,
            dropped_at: None,
            retry_at: 0.0,
            backoff: RETRY_MIN,
            counters: None,
            silent_told: false,
            routes: Routes::Check,
            exit_lookup_wanted: false,
        }
    }

    pub(crate) fn later(&mut self, job: Job, mono: f64, delay: Duration) {
        let at = mono + delay.as_secs_f64();
        let due = self.due.entry(job).or_insert(at);
        *due = due.min(at);
    }

    pub(crate) fn links_changed(&mut self, mono: f64) {
        if self.routes == Routes::Settled {
            self.routes = Routes::Check;
        }
        self.later(Job::Check, mono, LINKS_SETTLE);
    }

    pub(crate) fn wifi_changed(&mut self, mono: f64) {
        self.later(Job::Network, mono, NETWORK_SETTLE);
    }

    pub(crate) fn next_due(&self) -> Option<f64> {
        self.due.values().copied().reduce(f64::min)
    }

    pub(crate) fn take_exit_lookup(&mut self) -> bool {
        std::mem::take(&mut self.exit_lookup_wanted)
    }

    pub(crate) fn run_due(&mut self, w: &mut dyn Network) {
        let mono = w.mono();
        let ready: Vec<Job> = self
            .due
            .iter()
            .filter(|(_, at)| **at <= mono)
            .map(|(job, _)| *job)
            .collect();
        for job in ready {
            self.due.remove(&job);
            match job {
                Job::Start => self.start(w),
                Job::Check => self.check(w),
                Job::Network => self.network(w),
            }
        }
    }

    pub(super) fn retry_later(&mut self, now: f64) {
        self.retry_at = now + self.backoff.as_secs_f64();
        self.backoff = (self.backoff * 2).min(RETRY_MAX);
    }
}
