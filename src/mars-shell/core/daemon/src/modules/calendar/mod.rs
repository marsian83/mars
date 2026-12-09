mod acting;
mod calendars;
mod clock;
mod commands;
mod day_view;
mod events;
mod gathered;
#[cfg(test)]
mod goldens;
mod ical;
mod paths;
mod rows;
mod rrule;
mod series;
mod task;
mod view;
mod watches;

use std::time::Duration;

use mars_core_proto::Kind;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::DEFAULT_COMMAND_TIMEOUT;
use crate::module::Module;
use paths::cache_dir;
use paths::config_path;
use task::CalendarTask;

pub(super) struct Calendar;

impl Module for Calendar {
    fn id(&self) -> &'static str {
        "calendar"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("calendar".into(), Kind::State),
            ("calendar.list".into(), Kind::List),
            ("calendar.events/*".into(), Kind::List),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (!matches!(verb, "calendar.add" | "calendar.refresh")).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { CalendarTask::new(ctx)?.run().await })
    }
}
