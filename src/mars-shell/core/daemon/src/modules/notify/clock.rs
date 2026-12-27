use std::io;
use std::time::Instant;

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use super::runner::Runner;

const REGION_TOPIC: &str = "region";

impl Runner {
    pub(super) fn wall_time(&self) -> Zoned {
        let chosen = self
            .ctx
            .hub
            .get(REGION_TOPIC)
            .and_then(|region| TimeZone::get(region["time_zone"].as_str()?).ok());
        let zone = chosen.unwrap_or_else(TimeZone::system);
        Timestamp::now().to_zoned(zone)
    }

    pub(super) async fn tell_time(&mut self, wall: &Zoned) {
        let out = self.center.tell_time(wall, Instant::now());
        self.apply(out).await;
    }

    pub(super) async fn keep_time(&mut self) {
        self.tell_time(&self.wall_time()).await;
    }

    pub(super) async fn catch_up(&mut self) {
        self.keep_time().await;
        self.follow_the_desktop().await;
    }

    pub(super) fn set_alarm(&mut self) -> io::Result<()> {
        let next = self.center.next_wall_change(&self.wall_time());
        self.alarm.set(next)
    }
}
