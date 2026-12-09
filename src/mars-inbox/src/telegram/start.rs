use crate::lock::lock;
use std::fs;
use std::sync::Arc;

use anyhow::Result;
use grammers_client::peer::Peer;
use grammers_client::{Client, SenderPool};
use grammers_session::updates::UpdatesLike;
use log::{error, info};
use tokio::sync::mpsc;

use super::session::SqlSession;
use super::{Tg, login, notes, stories, sync};
use crate::Account;
use crate::bus::{Bus, State};
use crate::notify;
use crate::store::Store;

const WARM_CHATS: usize = 20;
const PICTURES_PER_REFRESH: u32 = 25;
const EXIT_NOT_PAIRED: i32 = 4;

pub(super) fn open(account: &Account) -> Result<Arc<Tg>> {
    let state_dir = account.state_dir()?;
    let cache = account.cache_dir()?;
    let (pictures, media) = (cache.join("pictures"), cache.join("media"));
    fs::create_dir_all(&pictures)?;
    fs::create_dir_all(&media)?;
    let store = Store::open(&state_dir.join("inbox.db"))?;
    store.quiet_groups();
    let session = SqlSession::open(&state_dir.join("session.db"))?;
    Ok(Tg::new(store, session, pictures, media))
}

pub(super) async fn start_bus(tg: &Arc<Tg>, account: &Account) -> Result<()> {
    let backend = Arc::clone(tg);
    let bus = Bus::start(&account.service, Arc::clone(&tg.store), backend).await?;
    tg.bus.set(bus).ok();
    if let (Some(bus), Some(account)) = (tg.bus.get(), tg.store.meta("account")) {
        bus.set_account(&account).await;
    }
    Ok(())
}

pub(super) fn connect(tg: &Tg, api_id: i32) -> (Client, mpsc::Receiver<UpdatesLike>) {
    let SenderPool {
        runner,
        handle,
        updates,
    } = SenderPool::new(Arc::clone(&tg.session), api_id);
    let client = Client::new(handle);
    tokio::spawn(runner.run());
    tg.client.set(client.clone()).ok();
    (client, updates)
}

pub(super) fn watch_notification_buttons(tg: &Arc<Tg>) {
    let for_buttons = Arc::clone(tg);
    tokio::spawn(async move {
        let watched = notify::watch(|outcome| notes::on_outcome(&for_buttons, outcome)).await;
        if let Err(e) = watched {
            error!("notification buttons: {e}");
        }
    });
}

pub(super) async fn sign_in(
    tg: &Tg,
    client: &Client,
    updates: &mut mpsc::Receiver<UpdatesLike>,
) -> Result<()> {
    let was_signed_in = tg.session.signed_in();
    let authorized = was_signed_in && client.is_authorized().await?;
    if was_signed_in && !authorized {
        tg.signed_out().await;
    }
    if !authorized {
        tg.set_state(State::Pairing, "").await;
        match login::by_qr(tg, client, updates).await? {
            login::Outcome::SignedIn => info!("signed in"),
            login::Outcome::GaveUp => {
                info!("nobody scanned the code");
                std::process::exit(EXIT_NOT_PAIRED);
            }
        }
    }
    tg.set_state(State::Connecting, "").await;
    Ok(())
}

pub(super) async fn learn_account(tg: &Tg, client: &Client) -> Result<()> {
    let me = client.get_me().await?;
    *lock(&tg.self_id) = sync::chat_id(me.id());
    let account = me.phone().map_or_else(
        || me.full_name(),
        |phone| format!("+{}", phone.trim_start_matches('+')),
    );
    if tg.store.meta("account").is_some_and(|was| was != account) {
        tg.store.wipe()?;
    }
    tg.store.set_meta("account", &account)?;
    if let Some(bus) = tg.bus.get() {
        bus.set_account(&account).await;
    }
    Ok(())
}

pub(super) async fn sync_chats(tg: &Arc<Tg>, client: &Client) -> Result<()> {
    let chats = sync::dialogs(tg, client).await?;
    tg.set_state(State::Connected, "").await;
    stories::sweep(Arc::clone(tg));
    stories::list_if_old(tg);
    if let Some(bus) = tg.bus.get() {
        bus.unread_changed().await;
        bus.history("").await;
    }
    let behind = Arc::clone(tg);
    tokio::spawn(async move {
        for (chat, _) in chats.iter().take(WARM_CHATS) {
            behind.warm(chat).await;
        }
        let fetched = fetch_pictures(&behind, &chats).await;
        behind.history_changed("").await;
        info!("pictures: {fetched} fetched");
    });
    Ok(())
}

async fn fetch_pictures(tg: &Tg, chats: &[(String, Peer)]) -> u32 {
    let mut fetched = 0;
    for (chat, peer) in chats {
        if tg.fetch_picture(chat, peer).await {
            fetched += 1;
            if fetched % PICTURES_PER_REFRESH == 0 {
                tg.history_changed("").await;
            }
        }
    }
    fetched
}
