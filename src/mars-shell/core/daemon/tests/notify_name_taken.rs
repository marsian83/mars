#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use common::{Bus, BusKind, Core, SHORT_WAIT, eventually, snap};
use zbus::fdo::{DBusProxy, RequestNameFlags};

const NAME: &str = "org.freedesktop.Notifications";

async fn take_the_name_again_and_again(bus: String) {
    let conn = zbus::connection::Builder::address(bus.as_str())
        .unwrap()
        .build()
        .await
        .unwrap();
    let dbus = DBusProxy::new(&conn).await.unwrap();
    let flags = RequestNameFlags::AllowReplacement
        | RequestNameFlags::ReplaceExisting
        | RequestNameFlags::DoNotQueue;
    loop {
        dbus.request_name(NAME.try_into().unwrap(), flags)
            .await
            .unwrap();
    }
}

#[test]
fn a_server_that_takes_the_name_the_moment_core_has_it_is_told_of() {
    let bus = Bus::start(BusKind::Session);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.spawn(take_the_name_again_and_again(bus.address.clone()));
    let core = Core::start_with(
        &["--modules", "notify", "--allow", "notify"],
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
    );
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "notify")["server"] == "lost"
    });
}
