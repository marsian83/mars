mod actions;
mod backend;
mod buttons;
mod credentials;
mod folders;
mod format;
mod incoming;
mod info;
mod login;
mod media;
mod notes;
mod pins;
mod polls;
mod reactors;
mod search;
mod session;
mod share;
mod start;
mod stories;
mod summary;
mod sync;
mod tg;
mod topics;
mod updates;
mod usernames;
mod voice;

use anyhow::Result;

pub(crate) use tg::{APP, Tg};

pub(crate) async fn run(account: crate::Account) -> Result<()> {
    let (api_id, _) = credentials::app()?;
    let tg = start::open(&account)?;
    start::start_bus(&tg, &account).await?;
    let (client, mut updates) = start::connect(&tg, api_id);
    start::watch_notification_buttons(&tg);
    start::sign_in(&tg, &client, &mut updates).await?;
    start::learn_account(&tg, &client).await?;
    start::sync_chats(&tg, &client).await?;
    Box::pin(updates::follow(&tg, &client, updates)).await
}
