use std::time::Duration;

pub(super) const GRACE: Duration = Duration::from_secs(25);
pub(super) const TICK_ON: Duration = Duration::from_secs(10);
pub(super) const TICK_VERIFY: Duration = Duration::from_secs(3);
pub(super) const TICK_WHILE_AN_APP_IS_ON: Duration = Duration::from_mins(5);
pub(super) const RETRY_MIN: Duration = Duration::from_secs(10);
pub(super) const RETRY_MAX: Duration = Duration::from_mins(5);
pub(super) const STALL_AFTER: Duration = Duration::from_secs(75);
pub(super) const SILENT_RESTART: Duration = Duration::from_secs(45);
pub(super) const RECHECK_ROUTES: Duration = Duration::from_secs(3);
pub(super) const LINKS_SETTLE: Duration = Duration::from_millis(400);
pub(super) const NETWORK_SETTLE: Duration = Duration::from_millis(800);
pub(super) const SETTLED_MARGIN: Duration = Duration::from_millis(500);
pub(super) const RETRY_AT_LEAST: Duration = Duration::from_secs(1);
pub(super) const STALLED_PACKETS_SENT: i64 = 10;
