use std::collections::BTreeSet;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::json;

use super::clock::local_now;
use super::events::Event;
use super::gathered::Gathered;
use super::paths::timers_path;
use super::rows::agenda;
use super::rows::days_from;
use super::rows::days_of_topic;
use super::rows::event_row;
use super::view;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::launcher::timers;

pub(super) struct View {
    pub(super) today: Date,
    pub(super) loading: bool,
    pub(super) gathered: Gathered,
    pub(super) open: BTreeSet<String>,
}

impl View {
    fn events_on(&self, day: Date) -> &[Event] {
        self.gathered.days.get(&day).map_or(&[], Vec::as_slice)
    }

    pub(super) fn meeting_link(&self, row_id: &str) -> Result<&str, CmdError> {
        let missing = || CmdError::not_found(format!("no event {row_id}"));
        let (day, key) = row_id.split_once('|').ok_or_else(missing)?;
        let day: Date = day.parse().map_err(|_| missing())?;
        let event = self
            .events_on(day)
            .iter()
            .find(|event| event.key() == key)
            .ok_or_else(missing)?;
        if event.link.is_empty() {
            return Err(CmdError::bad_request(format!(
                "{row_id} has no meeting link"
            )));
        }
        Ok(&event.link)
    }

    pub(super) fn publish(&self, ctx: &Ctx, here: &TimeZone) {
        let now = local_now(here);
        let tomorrow = self
            .today
            .tomorrow()
            .map_or(&[][..], |day| self.events_on(day));
        let next = view::next(self.events_on(self.today), tomorrow, self.today, &now).map(
            |(event, text)| {
                let mut row = event_row(event, event.start.date(), &now);
                row["sub"] = text.into();
                row
            },
        );
        let hero = view::hero(self.today);
        ctx.state(
            "calendar",
            json!({"loading": self.loading, "today": self.today.to_string(),
                   "calendars": self.gathered.list.len(),
                   "hero": {"day": hero.day, "weekday": hero.weekday, "week": hero.month_and_week},
                   "next": next, "title": view::day_title(self.today, self.today)}),
        );
        ctx.list("calendar.list", self.gathered.list.clone());
        let pending = timers::load(&timers_path());
        for topic in &self.open {
            let rows = days_of_topic(topic).map_or_else(Vec::new, |(from, to)| {
                days_from(from, to)
                    .flat_map(|day| agenda(day, self.events_on(day), &pending, &now, here))
                    .collect()
            });
            ctx.list(topic, rows);
        }
    }
}
