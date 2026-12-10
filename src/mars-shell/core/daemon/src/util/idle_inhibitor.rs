use std::os::fd::OwnedFd;

use zbus::zvariant::OwnedFd as BusFd;

use crate::util::objmgr;

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";
const WHAT: &str = "idle";
const WHO: &str = "mars-shell";
const MODE: &str = "block";

pub struct IdleInhibitor {
    _held_until_dropped: OwnedFd,
}

impl IdleInhibitor {
    pub async fn take(why: &str) -> zbus::Result<IdleInhibitor> {
        let connection = objmgr::system_bus().await?;
        let reply = connection
            .call_method(
                Some(LOGIND),
                LOGIND_PATH,
                Some(LOGIND_MANAGER),
                "Inhibit",
                &(WHAT, WHO, why, MODE),
            )
            .await?;
        let held: BusFd = reply.body().deserialize()?;
        Ok(IdleInhibitor {
            _held_until_dropped: held.into(),
        })
    }
}
