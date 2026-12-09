use anyhow::Result;
use futures_util::TryStreamExt;

use super::search::uid_set;
use super::session::{Session, bounded};

pub(crate) async fn noop(session: &mut Session) -> Result<()> {
    bounded(async { Ok(session.noop().await?) }).await
}

pub(crate) async fn store(session: &mut Session, uids: &[u32], change: &str) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    bounded(async {
        let _: Vec<_> = session
            .uid_store(uid_set(uids), change)
            .await?
            .try_collect()
            .await?;
        Ok(())
    })
    .await
}

pub(crate) async fn append(
    session: &mut Session,
    folder: &str,
    flags: &str,
    mail: &[u8],
) -> Result<()> {
    bounded(async { Ok(session.append(folder, Some(flags), None, mail).await?) }).await
}

pub(crate) async fn expunge(session: &mut Session, uids: &[u32]) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    store(session, uids, "+FLAGS.SILENT (\\Deleted)").await?;
    bounded(async {
        let _: Vec<_> = session
            .uid_expunge(uid_set(uids))
            .await?
            .try_collect()
            .await?;
        Ok(())
    })
    .await
}

pub(crate) async fn move_to(session: &mut Session, uids: &[u32], folder: &str) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    bounded(async { Ok(session.uid_mv(uid_set(uids), folder).await?) }).await
}
