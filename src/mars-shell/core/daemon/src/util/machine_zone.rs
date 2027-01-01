use jiff::tz::TimeZone;

use crate::hub::Hub;

pub const REGION_TOPIC: &str = "region";

#[must_use]
pub fn machine_zone(hub: &Hub) -> TimeZone {
    hub.get(REGION_TOPIC)
        .and_then(|region| TimeZone::get(region["time_zone"].as_str()?).ok())
        .unwrap_or_else(TimeZone::system)
}
