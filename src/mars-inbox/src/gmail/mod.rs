mod backend;
mod daemon;
mod drafts;
mod files;
mod find;
mod gm;
mod imap;
mod labels;
mod layout;
mod login;
mod mail;
mod nesting;
mod notes;
mod parsed;
mod people;
mod quote;
mod reading;
mod send;
#[cfg(test)]
mod stand_in;
mod sync;
mod watch;

use anyhow::Result;

use gm::Gm;

pub(crate) const APP: &str = "Gmail";

pub(crate) async fn run(account: crate::Account) -> Result<()> {
    let gm = daemon::start(&account).await?;
    daemon::serve(&gm).await
}
