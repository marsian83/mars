use std::io::IsTerminal;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use log::info;
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::store::DevicePropsOverride;
use whatsapp_rust::wacore::store::device::default_history_sync_config;
use whatsapp_rust::{EventDelivery, PresencePolicy};

use super::{Wa, connection, incoming};
use crate::bus::State;

pub(super) async fn build(wa: &Arc<Wa>) -> Result<Bot> {
    let session = wa.state_dir.join("whatsapp.db");
    let session = session
        .to_str()
        .ok_or_else(|| anyhow!("state path is not UTF-8"))?;
    let session = SqliteStore::open(session)
        .await
        .map_err(|e| anyhow!("session: {e}"))?;

    let (for_qr, for_connect, for_logout, for_events, for_messages) = (
        Arc::clone(wa),
        Arc::clone(wa),
        Arc::clone(wa),
        Arc::clone(wa),
        Arc::clone(wa),
    );
    Bot::builder()
        .with_backend(session)
        .with_presence_policy(PresencePolicy::Manual)
        .with_event_delivery(EventDelivery::BoundedConcurrent {
            capacity: 16384,
            max_concurrency: 16,
        })
        .with_device_props(device_props())
        .on_qr_code(move |code, timeout| {
            let wa = Arc::clone(&for_qr);
            async move { show_code(&wa, &code, timeout.as_secs()).await }
        })
        .on_connected(move |client| {
            let wa = Arc::clone(&for_connect);
            async move { connection::on_connected(&wa, client).await }
        })
        .on_logged_out(move |event| {
            let wa = Arc::clone(&for_logout);
            async move { connection::on_logged_out(&wa, event).await }
        })
        .on_event_for(incoming::KINDS, move |event, client| {
            let wa = Arc::clone(&for_events);
            async move { incoming::on_event(&wa, &client, &event).await }
        })
        .on_message(move |ctx| {
            let wa = Arc::clone(&for_messages);
            async move { incoming::on_message(&wa, ctx).await }
        })
        .build()
        .await
        .map_err(|e| anyhow!("client: {e}"))
}

fn device_props() -> DevicePropsOverride {
    DevicePropsOverride::new()
        .with_os("Linux")
        .with_platform_type(wa::device_props::PlatformType::DESKTOP)
        .with_require_full_sync(true)
        .with_history_sync_config({
            let mut history = default_history_sync_config();
            history.full_sync_days_limit = Some(365);
            history.on_demand_ready = Some(true);
            history.complete_on_demand_ready = Some(true);
            history
        })
}

async fn show_code(wa: &Wa, code: &str, valid_secs: u64) {
    info!("not linked: showing a code to scan (valid {valid_secs} s)");
    wa.set_state(State::Pairing, code).await;
    if std::io::stderr().is_terminal() {
        std::process::Command::new("qrencode")
            .args(["-t", "ANSIUTF8", code])
            .status()
            .ok();
    }
}
