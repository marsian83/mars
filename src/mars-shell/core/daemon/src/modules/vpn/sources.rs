use std::future;
use std::time::Duration;

use super::keeping::Keeping;
use super::keeping::Wake;
use crate::util::uevent::Uevents;

const UEVENT_SETTLE: Duration = Duration::from_millis(100);

pub(super) fn open_uevents() -> Option<Uevents> {
    Uevents::open()
        .inspect_err(|e| {
            log::warn!("vpn: no uevents ({e}); interfaces are seen only with the files' changes");
        })
        .ok()
}

pub(super) async fn keeper_wake(keeping: Option<&mut Keeping>) -> anyhow::Result<Wake> {
    match keeping {
        Some(keeping) => keeping.next().await,
        None => future::pending().await,
    }
}

pub(super) fn keep(keeping: Option<&mut Keeping>, wake: Wake) {
    if let Some(keeping) = keeping {
        keeping.handle(wake);
    }
}

pub(super) async fn net_uevent(uevents: Option<&Uevents>) -> std::io::Result<()> {
    match uevents {
        Some(u) => u.event(b"SUBSYSTEM=net", UEVENT_SETTLE).await,
        None => future::pending().await,
    }
}
