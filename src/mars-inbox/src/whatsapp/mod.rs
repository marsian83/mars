mod actions;
mod backend;
mod bot;
mod calls;
mod chats;
mod connection;
mod daemon;
mod details;
mod incoming;
mod info;
mod links;
mod media;
mod mentions;
mod notes;
mod pins;
mod polls;
mod presence;
mod send_text;
mod share;
mod startup;
mod stories;
mod stream;
mod video;
mod voice;

use crate::lock::lock;
use std::sync::Arc;

use anyhow::{Result, bail};
use log::info;

use crate::bus::State;
use daemon::{
    EXIT_LOGGED_OUT, EXIT_NOT_PAIRED, LOOKUP, VIEWING_FOR, Wa, disable_unit, is_group, kept,
    send_in,
};

pub(crate) use daemon::APP;

pub(crate) async fn run(account: crate::Account) -> Result<()> {
    let wa = Wa::open(account)?;
    startup::prepare(&wa)?;
    startup::start_bus(&wa).await?;
    let bot = bot::build(&wa).await?;
    let client = bot.client();
    wa.client.set(Arc::clone(&client)).ok();
    if client.pn().is_some() {
        wa.set_state(State::Connecting, "").await;
    }

    presence::watch(&wa);
    stories::sweep(Arc::clone(&wa));
    notes::watch(&wa);

    let mut handle = bot.spawn();
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        outcome = &mut handle => {
            if *lock(&wa.leaving) {
                std::process::exit(EXIT_LOGGED_OUT);
            }
            if client.pn().is_none() {
                info!("nobody linked this device; not staying around");
                disable_unit();
                std::process::exit(EXIT_NOT_PAIRED);
            }
            bail!("the client stopped: {outcome:?}");
        }
        _ = term.recv() => {
            *lock(&wa.leaving) = true;
            info!("stopped: {:?}", handle.shutdown().await.run);
        }
        _ = tokio::signal::ctrl_c() => {
            *lock(&wa.leaving) = true;
            info!("stopped: {:?}", handle.shutdown().await.run);
        }
    }
    Ok(())
}
