use std::time::{Duration, Instant};

use jiff::tz::TimeZone;

use super::super::look;
use super::Msg;

const ACTIVITY_LASTS: Duration = Duration::from_secs(25);

#[derive(Clone, Debug)]
pub(super) struct Doing {
    pub person: String,
    pub name: String,
    what: String,
    pub picture: String,
    until: Instant,
}

#[derive(Clone, Debug, Default)]
pub(in super::super) struct About {
    doing: Vec<Doing>,
    presence: String,
    group: bool,
}

impl About {
    pub(super) fn reset(&mut self, group: bool) {
        self.doing.clear();
        self.presence.clear();
        self.group = group;
    }

    pub(in super::super) fn activity(&mut self, activity: &Msg, now: Instant) {
        let of = |key| look::text(activity, key).to_string();
        let person = of("person");
        self.stopped(&person);
        let what = of("what");
        if !what.is_empty() {
            self.doing.push(Doing {
                person,
                name: of("name"),
                what,
                picture: of("picture"),
                until: now + ACTIVITY_LASTS,
            });
        }
    }

    fn stopped(&mut self, person: &str) {
        self.doing.retain(|d| d.person != person);
    }

    pub(super) fn said(&mut self, person: &str) {
        if self.doing.len() == 1 {
            self.doing.clear();
        } else {
            self.stopped(person);
        }
    }

    pub(in super::super) fn seen(&mut self, online: bool, at: i64, now: i64, tz: &TimeZone) {
        self.presence = if online {
            "online".into()
        } else if at != 0 {
            look::last_seen(at, now, tz)
        } else {
            String::new()
        };
    }

    pub(in super::super) fn lapse(&mut self, now: Instant) -> bool {
        let n = self.doing.len();
        self.doing.retain(|d| d.until > now);
        n != self.doing.len()
    }

    pub(in super::super) fn next_lapse(&self) -> Option<Instant> {
        self.doing.iter().map(|d| d.until).min()
    }

    pub(super) fn text(&self) -> String {
        let Some(Doing { name, what, .. }) = self.doing.first() else {
            return self.presence.clone();
        };
        let doing = if what == "recording" {
            "recording a voice message…"
        } else {
            "typing…"
        };
        if self.group && !name.is_empty() {
            format!("{name} is {doing}")
        } else {
            doing.into()
        }
    }

    pub(super) fn typing(&self) -> bool {
        self.typist().is_some()
    }

    pub(super) fn typist(&self) -> Option<&Doing> {
        self.doing.iter().find(|d| d.what == "typing")
    }
}
