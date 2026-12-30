use std::future::Future;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use async_imap::error::Error as ImapError;

use super::Folders;
use super::refused::refusal;
use super::wire::{Wire, dial};

pub(crate) type Session = async_imap::Session<Wire>;

const LONGEST: Duration = Duration::from_mins(1);
const NOOP_WITHIN: Duration = Duration::from_secs(10);

pub(crate) async fn answers(session: &mut Session) -> bool {
    tokio::time::timeout(NOOP_WITHIN, session.noop())
        .await
        .is_ok_and(|done| done.is_ok())
}

pub(crate) async fn bounded<T>(exchange: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(LONGEST, exchange)
        .await
        .map_err(|_| ImapError::ConnectionLost)?
}

pub(crate) fn broken(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| {
        cause.is::<std::io::Error>()
            || matches!(
                cause.downcast_ref::<ImapError>(),
                Some(ImapError::Io(_) | ImapError::ConnectionLost | ImapError::Parse(_))
            )
    })
}

async fn back_to_all(session: &mut Session, folders: &Folders) -> Result<()> {
    let opened = bounded(async { Ok(session.select_condstore(&folders.all).await?) }).await;
    opened.map(|_| ()).map_err(|e| {
        anyhow!(ImapError::ConnectionLost).context(format!("opening All Mail again: {e:#}"))
    })
}

pub(crate) async fn in_folder<T>(
    session: &mut Session,
    folders: &Folders,
    folder: &str,
    job: impl AsyncFnOnce(&mut Session) -> Result<T>,
) -> Result<T> {
    let opened = bounded(async { Ok(session.select(folder).await?) }).await;
    let done = match opened {
        Ok(_) => job(session).await,
        Err(e) => Err(e),
    };
    back_to_all(session, folders).await?;
    done
}

pub(crate) async fn connect(address: &str, password: &str) -> Result<(Session, Folders)> {
    bounded(async {
        let mut client = async_imap::Client::new(dial().await?);
        client
            .read_response()
            .await?
            .ok_or(ImapError::ConnectionLost)?;
        let mut session = match client.login(address, password).await {
            Ok(session) => session,
            Err((ImapError::No(said), _)) => match refusal(&said) {
                Some(refused) => return Err(refused.into()),
                None => bail!("Gmail can't sign in now: {said}"),
            },
            Err((e, _)) => return Err(e.into()),
        };
        let folders = Folders::find(&mut session).await?;
        let opened = session.select_condstore(&folders.all).await?;
        let folders = Folders {
            validity: opened.uid_validity.unwrap_or(0),
            modseq: opened.highest_modseq.unwrap_or(0),
            ..folders
        };
        Ok((session, folders))
    })
    .await
}
