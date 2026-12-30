use std::collections::HashSet;

use anyhow::{Result, bail};

use super::Refusals;
use crate::gmail::Gm;
use crate::gmail::imap::{self, OUTLINE, Row, Session, uid_set};
use crate::gmail::mail::{self, GMAIL_ID};

fn criteria(message: &str) -> String {
    match message.strip_prefix(GMAIL_ID) {
        Some(gmail_id) => format!("X-GM-MSGID {gmail_id}"),
        None => format!("HEADER Message-ID {}", imap::quoted(message)),
    }
}

pub(crate) async fn uids_of(session: &mut Session, message: &str) -> Result<Vec<u32>> {
    let uids = imap::search(session, &criteria(message)).await?;
    if uids.is_empty() {
        bail!("Gmail has no such mail any more");
    }
    Ok(uids)
}

pub(crate) async fn change_mail(gm: &Gm, message: &str, change: &str) -> Result<()> {
    gm.with_session(async |session, _| {
        let uids = uids_of(session, message).await?;
        imap::store(session, &uids, change).await
    })
    .await
}

pub(crate) async fn change_thread(gm: &Gm, chat: &str, change: &str) -> Result<()> {
    gm.with_session(async |session, _| {
        let uids = imap::search(session, &format!("X-GM-THRID {chat}")).await?;
        imap::store(session, &uids, change).await
    })
    .await
}

pub(crate) async fn mark_seen(gm: &Gm, chat: &str) -> Result<u32> {
    gm.with_session(async |session, _| {
        let mut uids = imap::search(session, &format!("X-GM-THRID {chat}")).await?;
        let mut not_shown = Vec::new();
        if Refusals::remembered(&gm.store).waits_for(chat) {
            not_shown = mails_not_kept(gm, session, chat, &uids).await?;
            uids.retain(|uid| not_shown.iter().all(|row| row.uid != *uid));
        }
        imap::store(session, &uids, "+FLAGS.SILENT (\\Seen)").await?;
        let unread = not_shown.iter().filter(|row| !row.seen).count();
        Ok(u32::try_from(unread).unwrap_or(u32::MAX))
    })
    .await
}

async fn mails_not_kept(
    gm: &Gm,
    session: &mut Session,
    chat: &str,
    uids: &[u32],
) -> Result<Vec<Row>> {
    let kept: HashSet<String> = gm
        .store
        .messages(chat, 0, u32::MAX)?
        .into_iter()
        .map(|shown| shown.id)
        .collect();
    let mut rows = imap::fetch(session, &uid_set(uids), OUTLINE, "").await?;
    rows.retain(|row| !row.draft && !kept.contains(&mail::id_in_header(&row.data, row.gmail_id)));
    Ok(rows)
}

pub(crate) async fn change_newest(gm: &Gm, chat: &str, change: &str) -> Result<()> {
    gm.with_session(async |session, _| {
        let uids = imap::search(session, &format!("X-GM-THRID {chat}")).await?;
        imap::store(session, &uids[uids.len().saturating_sub(1)..], change).await
    })
    .await
}

pub(crate) async fn trash_mail(gm: &Gm, message: &str) -> Result<()> {
    gm.with_session(async |session, folders| {
        if folders.trash.is_empty() {
            bail!("this account has no bin");
        }
        let uids = uids_of(session, message).await?;
        imap::move_to(session, &uids, &folders.trash).await
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::criteria;

    #[test]
    fn a_mail_is_found_by_its_message_id_or_by_gmail_s() {
        assert_eq!(
            criteria("a1@example.com"),
            "HEADER Message-ID \"a1@example.com\""
        );
        assert_eq!(criteria("gmail-1782"), "X-GM-MSGID 1782");
    }
}
