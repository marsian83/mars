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
struct Presence {
    text: String,
    last_seen: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub(in super::super) struct About {
    doing: Vec<Doing>,
    presence: Presence,
    group: bool,
}

impl About {
    pub(super) fn reset(&mut self, group: bool) {
        self.doing.clear();
        self.presence = Presence::default();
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
        let last_seen = (!online && at != 0).then_some(at);
        self.presence = Presence {
            text: if online {
                "online".into()
            } else {
                String::new()
            },
            last_seen,
        };
        self.write_last_seen(now, tz);
    }

    pub(in super::super) fn write_last_seen(&mut self, now: i64, tz: &TimeZone) {
        if let Some(at) = self.presence.last_seen {
            self.presence.text = look::last_seen(at, now, tz);
        }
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
            return self.presence.text.clone();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_someone_was_last_seen_is_written_again_for_another_zone() {
        const SEEN: i64 = 1_767_258_300;
        const NOW: i64 = SEEN + 600;
        let mut about = About::default();
        about.seen(false, SEEN, NOW, &TimeZone::UTC);
        assert_eq!(about.text(), "last seen 09:05");

        about.write_last_seen(NOW, &TimeZone::get("Asia/Kolkata").unwrap());
        assert_eq!(about.text(), "last seen 14:35");

        about.seen(true, 0, NOW, &TimeZone::UTC);
        about.write_last_seen(NOW, &TimeZone::UTC);
        assert_eq!(about.text(), "online");
    }
}
