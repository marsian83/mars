mod actions;
mod activity;
mod api;
mod availability;
mod backend;
mod cache;
mod channels;
mod clips;
mod dress;
mod emoji;
mod emoji_files;
mod events;
mod files;
mod huddles;
mod me;
mod names;
mod notes;
mod opened;
mod orgs;
mod people;
mod pins;
mod reactions;
mod replies;
mod rich;
mod scheduled;
mod search;
mod session;
mod sl;
mod snappy;
mod socket;
mod sync;
mod text;
mod unfurls;
mod workspace;

use std::fs;
use std::sync::Arc;

use anyhow::Result;

use crate::bus::Bus;
use crate::store::Store;

pub(crate) use cache::{cached, named_after};
pub(crate) use emoji_files::emoji_wanted;
pub(crate) use sl::Sl;

pub(crate) const APP: &str = "Slack";

pub(crate) async fn run(account: crate::Account) -> Result<()> {
    let state_dir = account.state_dir()?;
    let cache_dir = account.cache_dir()?;
    for dir in ["pictures", "media", "emoji"] {
        fs::create_dir_all(cache_dir.join(dir))?;
    }
    let store = Store::open(&state_dir.join("inbox.db"))?;
    store.quiet_groups();
    let sl = Sl::new(store, state_dir, cache_dir, workspace::user_agent());
    let backend = Arc::clone(&sl);
    let bus = Bus::start(&account.service, Arc::clone(&sl.store), backend).await?;
    sl.bus.set(bus).ok();
    activity::start(&sl);
    workspace::watch_buttons(&sl);
    let working = Arc::clone(&sl);
    tokio::spawn(async move { working.live().await });
    tokio::signal::ctrl_c().await?;
    Ok(())
}
