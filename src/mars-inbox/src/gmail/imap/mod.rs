mod change;
mod fetch;
mod folders;
mod refused;
mod row;
mod search;
mod session;
mod utf7;
#[cfg(not(test))]
mod wire;

pub(super) use change::{append, expunge, move_to, noop, store};
pub(super) use fetch::{CHANGES, OUTLINE, PARTIAL, SHALLOW, THREADS, WHOLE, fetch};
pub(super) use folders::Folders;
pub(super) use refused::{Declined, Refused};
pub(super) use row::Row;
pub(super) use search::{DRAFTS, any_of, gmail_search, labelled, quoted, search, uid_set};
pub(super) use session::{Session, answers, bounded, broken, connect, in_folder};
pub(super) use utf7::to_utf7;

#[cfg(test)]
mod wire {
    pub(super) type Wire = tokio::io::DuplexStream;

    pub(super) async fn dial() -> anyhow::Result<Wire> {
        std::future::ready(Err(anyhow::anyhow!("no test reaches Gmail"))).await
    }
}
