use crate::lock::lock;

use log::{error, info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::types::events::{Disconnected, TemporaryBan};

use crate::bus::State;
use crate::notify::{self, Notification};
use crate::whatsapp::{APP, Wa};
use std::time::Duration;

const HOUR: Duration = Duration::from_hours(1);

pub(super) async fn on_paired(wa: &Wa) {
    wa.set_state(State::Connecting, "").await;
}

pub(super) async fn on_disconnected(wa: &Wa, client: &Client, disconnected: &Disconnected) {
    if !*lock(&wa.leaving) && client.pn().is_some() {
        info!("disconnected ({:?}); reconnecting", disconnected.reason);
        wa.set_state(State::Connecting, "").await;
    }
}

pub(super) async fn on_temporary_ban(ban: &TemporaryBan) {
    error!(
        "WhatsApp has suspended this account for {:?}: {:?}",
        ban.expire, ban.message
    );
    let hours = u64::try_from(ban.expire.num_seconds())
        .unwrap_or(0)
        .div_ceil(HOUR.as_secs());
    let body = format!(
        "WhatsApp has paused this account for about {hours} h. Using it only on the phone until then is the safe thing to do."
    );
    notify_critical("WhatsApp paused this account", &body).await;
}

pub(super) async fn on_client_outdated() {
    error!("WhatsApp says this client is too old to connect");
    notify_critical(
        "WhatsApp needs an update here",
        "It no longer accepts this version of the inbox. Messages still reach your phone.",
    )
    .await;
}

pub(super) fn on_stream_replaced() -> ! {
    warn!("another program connected with this session; leaving it to that one");
    std::process::exit(0);
}

async fn notify_critical(title: &str, body: &str) {
    notify::send(Notification {
        app: APP,
        icon: "dialog-warning",
        title,
        body,
        critical: true,
        ..Default::default()
    })
    .await
    .ok();
}
