use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use grammers_client::update::Update;
use grammers_client::{Client, InvocationError};
use grammers_mtsender::UpdatesConfiguration;
use grammers_session::updates::UpdatesLike;
use log::warn;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;

use super::{Tg, incoming, media};

const SAVE_STATE_EVERY: Duration = Duration::from_mins(1);
const RETRY_AFTER_ERROR: Duration = Duration::from_secs(5);
const NOT_AUTHORIZED: i32 = 401;

fn not_authorized(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(rpc) if rpc.code == NOT_AUTHORIZED)
}

pub(super) async fn follow(
    tg: &Arc<Tg>,
    client: &Client,
    updates: mpsc::Receiver<UpdatesLike>,
) -> Result<()> {
    let mut stream = client
        .stream_updates(updates, UpdatesConfiguration { catch_up: true })
        .await
        .map_err(|e| anyhow!("updates: {e}"))?;
    let mut saved = Instant::now();
    let mut term = signal(SignalKind::terminate())?;
    loop {
        tokio::select! {
            update = stream.next() => match update {
                Ok(update) => Box::pin(on_update(tg, update)).await,
                Err(e) if not_authorized(&e) => tg.signed_out().await,
                Err(e) => on_stream_error(tg, client, &e).await,
            },
            _ = tokio::signal::ctrl_c() => break,
            _ = term.recv() => break,
        }
        if saved.elapsed() > SAVE_STATE_EVERY {
            stream.sync_update_state().await.ok();
            saved = Instant::now();
        }
    }
    stream.sync_update_state().await.ok();
    Ok(())
}

async fn on_update(tg: &Arc<Tg>, update: Update) {
    let small = match &update {
        Update::NewMessage(m) => Some(m.clone()),
        _ => None,
    };
    Box::pin(incoming::on_update(tg, update)).await;
    if let Some(message) = small {
        let tg = Arc::clone(tg);
        tokio::spawn(async move { media::fetch_small(&tg, &message).await });
    }
    if let Some(bus) = tg.bus.get() {
        bus.unread_changed().await;
    }
}

async fn on_stream_error(tg: &Tg, client: &Client, e: &InvocationError) {
    warn!("updates: {e}");
    if let Ok(false) = client.is_authorized().await {
        tg.signed_out().await;
    }
    tokio::time::sleep(RETRY_AFTER_ERROR).await;
}
