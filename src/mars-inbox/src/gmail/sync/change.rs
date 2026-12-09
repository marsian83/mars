use anyhow::{Result, bail};

use crate::gmail::Gm;
use crate::gmail::imap::{self, Session};
use crate::gmail::mail::GMAIL_ID;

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
