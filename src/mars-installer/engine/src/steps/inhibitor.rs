use std::os::fd::OwnedFd;
use std::pin::Pin;

use zbus::Connection;
use zbus::zvariant::OwnedFd as BusFd;

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";
const WHAT: &str = "sleep:shutdown:idle:handle-power-key:handle-suspend-key:handle-hibernate-key:handle-lid-switch";
const WHO: &str = "mars-installd";
const WHY: &str = "Mars is being installed";
const MODE: &str = "block";

pub struct Inhibitor {
    _held_until_dropped: OwnedFd,
}

#[derive(Debug, thiserror::Error)]
#[error("logind would not hold off sleep and shutdown: {0}")]
pub struct InhibitRefused(pub String);

pub type Inhibiting<'logind> =
    Pin<Box<dyn Future<Output = Result<Inhibitor, InhibitRefused>> + Send + 'logind>>;

pub trait Inhibitors: Send + Sync {
    fn hold_off_sleep_and_shutdown(&self) -> Inhibiting<'_>;
}

pub struct Logind;

impl Inhibitor {
    #[must_use]
    pub fn holding(fd: OwnedFd) -> Self {
        Self {
            _held_until_dropped: fd,
        }
    }
}

impl Inhibitors for Logind {
    fn hold_off_sleep_and_shutdown(&self) -> Inhibiting<'_> {
        Box::pin(async {
            let refused = |error: zbus::Error| InhibitRefused(error.to_string());
            let connection = Connection::system().await.map_err(refused)?;
            let reply = connection
                .call_method(
                    Some(LOGIND),
                    LOGIND_PATH,
                    Some(LOGIND_MANAGER),
                    "Inhibit",
                    &(WHAT, WHO, WHY, MODE),
                )
                .await
                .map_err(refused)?;
            let held: BusFd = reply.body().deserialize().map_err(refused)?;
            Ok(Inhibitor::holding(held.into()))
        })
    }
}
