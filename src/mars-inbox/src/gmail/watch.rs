use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use log::warn;

use super::Gm;
use super::gm::RETRY_AFTER;
use super::imap::{self, Refused};

const IDLE_FOR: Duration = Duration::from_mins(10);

pub(super) async fn watch(gm: Arc<Gm>) {
    loop {
        let Err(e) = idle(&gm).await;
        warn!("watching for changes: {e:#}");
        if e.is::<Refused>() {
            gm.signed_in.notified().await;
        } else {
            tokio::time::sleep(RETRY_AFTER).await;
        }
    }
}

async fn idle(gm: &Gm) -> Result<Infallible> {
    let login = gm.login()?;
    let (mut session, _) = imap::connect(&login.address, &login.password).await?;
    loop {
        gm.changed.notify_one();
        let mut waiting = session.idle();
        imap::bounded(async { Ok(waiting.init().await?) }).await?;
        let (woken, _stop) = waiting.wait_with_timeout(IDLE_FOR);
        woken.await?;
        session = imap::bounded(async { Ok(waiting.done().await?) }).await?;
    }
}
