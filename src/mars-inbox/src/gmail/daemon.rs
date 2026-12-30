use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use log::{error, warn};
use tokio::time::{Instant, sleep_until};

use super::gm::RETRY_AFTER;
use super::imap::Refused;
use super::login::Login;
use super::sync::{self, Arrival};
use super::watch::watch;
use super::{Gm, find, notes, people};
use crate::Account;
use crate::bus::{Bus, State};
use crate::lock::lock;
use crate::store::Store;

const RETRY_AFTER_LONGEST: Duration = Duration::from_mins(4);

pub(super) async fn start(account: &Account) -> Result<Arc<Gm>> {
    let gm = open_account(account).await?;
    listen_for_notification_buttons(&gm);
    connect_and_look(&gm).await?;
    gm.set_state(State::Connected, "").await;
    if let Some(bus) = gm.bus.get() {
        bus.history("").await;
    }
    tokio::spawn(watch(Arc::clone(&gm)));
    reread_kept_mails(&gm);
    Ok(gm)
}

async fn open_account(account: &Account) -> Result<Arc<Gm>> {
    let state_dir = account.state_dir()?;
    let media = account.cache_dir()?.join("media");
    std::fs::create_dir_all(&media)?;
    let store = Store::open(&state_dir.join("inbox.db"))?;
    let gm = Arc::new(Gm::new(store, state_dir, media));
    let backend = Arc::clone(&gm);
    let bus = Bus::start(&account.service, Arc::clone(&gm.store), backend).await?;
    gm.bus.set(bus).ok();
    Ok(gm)
}

fn listen_for_notification_buttons(gm: &Arc<Gm>) {
    let for_buttons = Arc::clone(gm);
    tokio::spawn(async move {
        let watched =
            crate::notify::watch(|outcome| notes::on_outcome(&for_buttons, outcome)).await;
        if let Err(e) = watched {
            error!("notification buttons: {e}");
        }
    });
}

async fn connect_and_look(gm: &Gm) -> Result<()> {
    match Login::load(&gm.state_dir) {
        Some(login) => *lock(&gm.login) = Some(login),
        None => {
            gm.wait_for_sign_in(gm.store.meta("account").as_deref().unwrap_or_default())
                .await;
        }
    }
    gm.set_state(State::Connecting, "").await;
    gm.connect().await?;
    gm.signed_in_as().await?;
    match sync::look(gm, Arrival::Found).await {
        Ok(None) => {}
        Ok(Some(e)) | Err(e) => warn!("first look at the inbox: {e:#}"),
    }
    Ok(())
}

fn reread_kept_mails(gm: &Arc<Gm>) {
    let rereading = Arc::clone(gm);
    tokio::spawn(async move {
        if let Err(e) = sync::reread(&rereading).await {
            warn!("reading kept mails again: {e:#}");
        }
    });
}

pub(super) async fn serve(gm: &Arc<Gm>) -> Result<()> {
    let mut retry = RETRY_AFTER;
    let mut again = None;
    loop {
        tokio::select! {
            () = gm.changed.notified() => {}
            () = reached(again) => {}
            () = gm.want.notified() => {
                find::look_wanted(gm).await;
                continue;
            }
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
        let looked = sync::look(gm, Arrival::Live).await;
        if looked.is_ok()
            && let Err(e) = people::harvest_if_due(gm).await
        {
            warn!("reading whom you wrote to: {e:#}");
        }
        let Some(e) = looked.unwrap_or_else(Some) else {
            retry = RETRY_AFTER;
            again = None;
            continue;
        };
        warn!("changes: {e:#}");
        again = Some(Instant::now() + retry);
        retry = (retry * 2).min(RETRY_AFTER_LONGEST);
        if let Some(why) = e.downcast_ref::<Refused>() {
            gm.refused(why).await?;
            gm.set_state(State::Connected, "").await;
        }
    }
}

async fn reached(when: Option<Instant>) {
    match when {
        Some(when) => sleep_until(when).await,
        None => pending().await,
    }
}

#[cfg(test)]
mod tests;
