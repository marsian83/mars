use std::future;
use std::io;
use std::time::Duration;

use super::profile;
use crate::util::state_file_watch::StateFileWatch;
use crate::util::uevent::Uevents;

pub(super) const BAR_READ_EVERY: Duration = Duration::from_secs(30);
const POWER_SUPPLY_EVENT: &[u8] = b"SUBSYSTEM=power_supply";
const POWER_BURST_SETTLE: Duration = Duration::from_millis(200);

pub(super) fn open_uevents() -> Option<Uevents> {
    Uevents::open()
        .inspect_err(|e| {
            log::warn!(
                "uevents: {e} (reads every {} s only)",
                BAR_READ_EVERY.as_secs()
            );
        })
        .ok()
}

pub(super) async fn power_event(u: Option<&Uevents>) -> io::Result<()> {
    match u {
        Some(u) => u.event(POWER_SUPPLY_EVENT, POWER_BURST_SETTLE).await,
        None => future::pending().await,
    }
}

pub(super) async fn sleep_logged(watch: &mut Option<StateFileWatch>) {
    if let Some(following) = watch {
        match Box::pin(following.changed()).await {
            Ok(()) => return,
            Err(e) => {
                log::warn!("power: the sleep log's watch ended: {e}");
                *watch = None;
            }
        }
    }
    future::pending::<()>().await;
}

pub(super) async fn profile_changed(p: Option<&mut profile::ProfileWatch>) -> io::Result<()> {
    match p {
        Some(p) => p.changed().await,
        None => future::pending().await,
    }
}
