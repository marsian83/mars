//! The account brought into the store, a thread at a time: the newest inbox threads the
//! first time, then whatever changed since the last look (CONDSTORE's MODSEQ), wherever
//! it changed (a reply sent from the phone, a thread read on the web).
//!
//! Gmail has no QRESYNC, so a mail deleted elsewhere never shows as a change: what left the
//! inbox is found by comparing the inbox with how it was at the last look instead.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use anyhow::{Result, bail};
use log::info;

use super::imap::{self, Folders, OUTLINE, Row, Session, THREADS, WHOLE, uid_set};
use super::mail::{self, GMAIL_ID, Mail, SHAPE};
use super::{Gm, drafts, labels, notes, people};
use crate::store::{Message, Shown, status};

/// Inbox threads kept from the first look; later ones come as they arrive.
const FIRST_THREADS: usize = 100;
/// The newest inbox mails kept track of (an inbox nobody archives holds tens of thousands).
const INBOX_TAIL: usize = 1000;
/// The first look tells the shell to list again after this many threads.
const SHOWN_EVERY: usize = 10;
const MODSEQ: &str = "modseq";
/// All Mail's newest UID at the last look: a mail above it is new, one below it only
/// changed (an old thread starred, labelled or moved back to the inbox elsewhere).
const NEWEST_UID: &str = "newest uid";
const VALIDITY: &str = "validity";
/// How the kept mails were read (mail::SHAPE once they all are as mails are read now).
const READ_AS: &str = "shape";
/// Mails read again per exchange, and how much of each: their text, not their attachments.
const REREAD_EVERY: usize = 50;
const REREAD_BYTES: usize = 256 * 1024;

/// Whether what's found arrived just now (shown and notified) or was there already.
#[derive(Clone, Copy, PartialEq)]
pub enum Arrival {
    Found,
    Live,
}

/// Brings the store up to date: all of it when there's no earlier look to go on (the first
/// time, after one failed, after Gmail renumbered All Mail), else what changed since.
pub async fn look(gm: &Gm, arrival: Arrival) -> Result<()> {
    gm.with_session(async |session, folders| {
        imap::noop(session).await?;
        let since = gm
            .store
            .meta(MODSEQ)
            .and_then(|modseq| modseq.parse::<u64>().ok());
        let same_folder = gm
            .store
            .meta(VALIDITY)
            .is_some_and(|validity| validity == folders.validity.to_string());
        let newest = match gm
            .store
            .meta(NEWEST_UID)
            .and_then(|uid| uid.parse::<u32>().ok())
        {
            Some(uid) if same_folder => uid,
            _ => newest_uid(session).await?,
        };
        gm.arrived_after.store(newest, Ordering::Relaxed);
        match since {
            Some(since) if same_folder => changed_threads(gm, session, since, arrival).await?,
            _ => first_look(gm, session, folders).await?,
        }
        drafts::check(gm, session, arrival).await?;
        labels::refresh(gm, session).await
    })
    .await?;
    if let Some(bus) = gm.bus.get() {
        bus.unread_changed().await;
    }
    Ok(())
}

/// The inbox's threads, the newest first, and the threads mails left the inbox from since
/// the last look.
async fn inbox_threads(gm: &Gm, session: &mut Session) -> Result<(Vec<u64>, HashSet<u64>)> {
    let inbox = imap::search(session, &imap::gmail_search("in:inbox")).await?;
    let tail = &inbox[inbox.len().saturating_sub(INBOX_TAIL)..];
    let unknown: Vec<u32> = {
        let known = gm.inbox.lock().unwrap();
        tail.iter()
            .filter(|uid| !known.contains_key(uid))
            .copied()
            .collect()
    };
    let found = imap::fetch(session, &uid_set(&unknown), THREADS, "").await?;
    let mut known = gm.inbox.lock().unwrap();
    known.extend(found.iter().map(|row| (row.uid, row.thread)));
    let now: HashMap<u32, u64> = tail
        .iter()
        .filter_map(|uid| Some((*uid, *known.get(uid)?)))
        .collect();
    let left = known
        .iter()
        .filter(|(uid, _)| !now.contains_key(uid))
        .map(|(_, thread)| *thread)
        .collect();
    let mut threads = Vec::new();
    for uid in tail.iter().rev() {
        if let Some(thread) = now.get(uid)
            && !threads.contains(thread)
        {
            threads.push(*thread);
        }
    }
    *known = now;
    Ok((threads, left))
}

/// The inbox's newest threads, and the kept ones that left it. What's kept stays (a mail is
/// known by its Message-ID, whatever UIDs Gmail gives it), so a first look cut short goes
/// on where it stopped the next time instead of fetching every mail again; the list fills
/// in as it goes.
async fn first_look(gm: &Gm, session: &mut Session, folders: &Folders) -> Result<()> {
    gm.inbox.lock().unwrap().clear();
    let (inbox, _) = inbox_threads(gm, session).await?;
    let mut threads: Vec<u64> = inbox.iter().take(FIRST_THREADS).copied().collect();
    for chat in gm.store.every_chat()? {
        if let Ok(thread) = chat.id.parse::<u64>()
            && !chat.archived
            && !inbox.contains(&thread)
        {
            threads.push(thread);
        }
    }
    for (looked, thread) in threads.into_iter().enumerate() {
        look_at_thread(gm, session, thread, Arrival::Found).await?;
        if looked % SHOWN_EVERY == SHOWN_EVERY - 1
            && let Some(bus) = gm.bus.get()
        {
            bus.history("").await;
        }
    }
    gm.store.set_meta(VALIDITY, &folders.validity.to_string())?;
    gm.store.set_meta(MODSEQ, &folders.modseq.to_string())?;
    gm.store
        .set_meta(NEWEST_UID, &newest_uid(session).await?.to_string())?;
    Ok(())
}

async fn newest_uid(session: &mut Session) -> Result<u32> {
    Ok(imap::fetch(session, "*", THREADS, "")
        .await?
        .iter()
        .map(|row| row.uid)
        .max()
        .unwrap_or(0))
}

async fn changed_threads(
    gm: &Gm,
    session: &mut Session,
    since: u64,
    arrival: Arrival,
) -> Result<()> {
    let tracked = !gm.inbox.lock().unwrap().is_empty();
    let (inbox, left) = inbox_threads(gm, session).await?;
    let rows = imap::fetch(session, "1:*", THREADS, &format!("(CHANGEDSINCE {since})")).await?;
    let mut threads: Vec<u64> = Vec::new();
    let mut take = |thread: u64| {
        if !threads.contains(&thread) {
            threads.push(thread);
        }
    };
    for row in &rows {
        if inbox.contains(&row.thread) || gm.store.chat(&row.thread.to_string())?.is_some() {
            take(row.thread);
        }
    }
    left.into_iter().for_each(&mut take);
    if !tracked {
        // (the first look of this run: what left the inbox while it wasn't running)
        for chat in gm.store.every_chat()? {
            if let Ok(thread) = chat.id.parse::<u64>()
                && !chat.archived
                && !inbox.contains(&thread)
            {
                take(thread);
            }
        }
    }
    for thread in threads {
        look_at_thread(gm, session, thread, arrival).await?;
    }
    let newest = rows
        .iter()
        .map(|row| row.modseq)
        .max()
        .unwrap_or(since)
        .max(since);
    gm.store.set_meta(MODSEQ, &newest.to_string())?;
    let arrived_after = gm.arrived_after.load(Ordering::Relaxed);
    let newest_uid = rows
        .iter()
        .map(|row| row.uid)
        .max()
        .unwrap_or(arrived_after)
        .max(arrived_after);
    gm.store.set_meta(NEWEST_UID, &newest_uid.to_string())?;
    Ok(())
}

/// Brings one thread into the store as Gmail has it now: its mails (whole, those kept
/// from a search too), which are read, starred, in the inbox, in Primary, its labels, and
/// the answer being written in it (a draft is never one of its mails).
pub(super) async fn look_at_thread(
    gm: &Gm,
    session: &mut Session,
    thread: u64,
    arrival: Arrival,
) -> Result<()> {
    let chat = thread.to_string();
    let uids = imap::search(session, &format!("X-GM-THRID {thread}")).await?;
    if uids.is_empty() {
        gm.fresh.lock().unwrap().remove(&chat);
        gm.store.delete_chat(&chat)?;
        gm.store.set_meta(&drafts::meta_key(&chat), "")?;
        gm.notes.forget(&chat).await;
        if let Some(bus) = gm.bus.get() {
            bus.history("").await;
        }
        return Ok(());
    }
    let (unsent, rows): (Vec<Row>, Vec<Row>) = imap::fetch(session, &uid_set(&uids), OUTLINE, "")
        .await?
        .into_iter()
        .partition(|row| row.draft);
    let primary = !rows.is_empty()
        && !imap::search(
            session,
            &format!(
                "X-GM-THRID {thread} {}",
                imap::gmail_search("category:primary")
            ),
        )
        .await?
        .is_empty();
    let in_inbox = rows.iter().any(Row::in_inbox);
    let ids: Vec<(String, &Row)> = rows
        .iter()
        .map(|row| (mail::id_in_header(&row.data, row.gmail_id), row))
        .collect();
    let kept: HashMap<String, Shown> = gm
        .store
        .messages(&chat, 0, u32::MAX)?
        .into_iter()
        .map(|shown| (shown.id.clone(), shown))
        .collect();
    let mut stale = HashSet::new();
    let known = gm
        .fresh
        .lock()
        .unwrap()
        .get(&chat)
        .cloned()
        .unwrap_or_default();
    let mut fresh = HashSet::new();
    for id in kept.keys() {
        if known.contains(id) {
            fresh.insert(id.clone());
            continue;
        }
        let Ok(mut mail) = gm.kept(&chat, id) else {
            continue;
        };
        if mail.stale() {
            stale.insert(id.clone());
        } else {
            if mail.shallow {
                mail.shallow = false;
                gm.store.set_raw(&chat, id, &serde_json::to_vec(&mail)?)?;
            }
            fresh.insert(id.clone());
        }
    }
    gm.fresh.lock().unwrap().insert(chat.clone(), fresh);
    let missing: Vec<u32> = ids
        .iter()
        .filter(|(id, _)| !kept.contains_key(id) || stale.contains(id))
        .map(|(_, row)| row.uid)
        .collect();
    for whole in imap::fetch(session, &uid_set(&missing), WHOLE, "").await? {
        let Some(mail) = mail::read(&whole.data, whole.gmail_id, chrono::Utc::now().timestamp())
        else {
            continue;
        };
        if kept.contains_key(&mail.id) {
            gm.store
                .reread(&chat, &mail.id, &mail.text, &serde_json::to_vec(&mail)?)?;
            if arrival == Arrival::Live {
                gm.announce(&chat, &mail.id).await;
            }
            continue;
        }
        let mine = mail.from.is(&gm.address());
        if !keep(gm, &chat, &mail, mine)? {
            continue;
        }
        gm.store.set_starred(&chat, &mail.id, whole.flagged)?;
        if arrival == Arrival::Live {
            gm.announce(&chat, &mail.id).await;
        }
        let arrived = whole.uid > gm.arrived_after.load(Ordering::Relaxed);
        if arrival == Arrival::Live
            && arrived
            && !mine
            && !whole.seen
            && primary
            && in_inbox
            && !gm.on_screen(&chat)
        {
            notes::show(gm, &chat, &mail).await;
        }
    }
    for (id, row) in &ids {
        let Some(shown) = kept.get(id) else { continue };
        if shown.starred != row.flagged
            && gm.store.set_starred(&chat, id, row.flagged)?
            && arrival == Arrival::Live
        {
            gm.announce(&chat, id).await;
        }
        if shown.me {
            note_gmail_id(gm, &chat, id, row.gmail_id)?;
        }
    }
    forget_gone(gm, &chat, &ids, &kept, arrival).await?;
    drafts::look_at_draft(
        gm,
        session,
        &chat,
        unsent.iter().max_by_key(|row| row.uid),
        rows.is_empty(),
    )
    .await?;
    gm.store
        .set_labels(&chat, &labels::of_thread(&rows, &gm.folders()))?;
    if !rows.is_empty() {
        let unread = rows.iter().filter(|row| !row.seen).count() as u32;
        gm.store
            .describe_chat(&chat, true, None, Some(unread), None, Some(!in_inbox))?;
        gm.store.set_kind(&chat, "mail", false)?;
        gm.store.set_stranger(&chat, !primary)?;
        gm.store.refresh_last(&chat)?;
    }
    if rows.is_empty() || unread_or_out(&rows, in_inbox) {
        gm.notes.forget(&chat).await;
    }
    if arrival == Arrival::Live {
        gm.chat_changed(&chat).await;
    }
    Ok(())
}

/// Nothing unread in the thread, or it left the inbox: its notification goes.
fn unread_or_out(rows: &[Row], in_inbox: bool) -> bool {
    rows.iter().all(|row| row.seen) || !in_inbox
}

/// Keeps a mail in its thread (the first one names the thread); false when it was kept already.
pub(super) fn keep(gm: &Gm, chat: &str, mail: &Mail, mine: bool) -> Result<bool> {
    let raw = serde_json::to_vec(mail)?;
    let kept = gm.store.add_message(
        &Message {
            chat,
            id: &mail.id,
            sender: &mail.from.address,
            sender_name: mail.from.called(),
            from_me: mine,
            ts: mail.ts,
            kind: "mail",
            text: &mail.text,
            quoted: "",
            quoted_id: "",
            status: status::SENT,
            raw: Some(&raw),
        },
        true,
        false,
    )?;
    if kept && gm.store.group_name(chat).is_none() {
        gm.store.describe_chat(
            chat,
            true,
            Some(mail::thread_name(&mail.subject)),
            None,
            None,
            None,
        )?;
    }
    if kept {
        people::note(gm, mail, mine)?;
    }
    Ok(kept)
}

/// An answer sent from here is kept before Gmail has its copy; once Gmail does, the mail is
/// known by Gmail's id too, so it can be told apart from one Gmail doesn't have yet.
fn note_gmail_id(gm: &Gm, chat: &str, id: &str, gmail_id: u64) -> Result<()> {
    let mut mail = gm.kept(chat, id)?;
    if mail.gmail_id == 0 {
        mail.gmail_id = gmail_id;
        gm.store.set_raw(chat, id, &serde_json::to_vec(&mail)?)?;
    }
    Ok(())
}

/// Mails the store holds that Gmail had and the thread no longer has (deleted, or in the
/// bin). An answer sent from here that Gmail hasn't filed yet stays.
async fn forget_gone(
    gm: &Gm,
    chat: &str,
    ids: &[(String, &Row)],
    kept: &HashMap<String, Shown>,
    arrival: Arrival,
) -> Result<()> {
    let here: HashSet<&str> = ids.iter().map(|(id, _)| id.as_str()).collect();
    for id in kept.keys().filter(|id| !here.contains(id.as_str())) {
        if gm.kept(chat, id)?.gmail_id == 0 {
            continue;
        }
        gm.fresh.lock().unwrap().remove(chat);
        if !gm.store.delete_message(chat, id)? || arrival == Arrival::Found {
            continue;
        }
        if let Some(bus) = gm.bus.get() {
            bus.deleted(chat, id).await;
        }
    }
    Ok(())
}

/// Reads again every mail kept before mails were read as they are now (their quote cut
/// off), a few dozen per exchange, each batch its own job (whatever the shell asks goes in
/// between); a thread opened meanwhile is read again whole as it opens.
pub async fn reread(gm: &Gm) -> Result<()> {
    if gm
        .store
        .meta(READ_AS)
        .is_some_and(|shape| shape == SHAPE.to_string())
    {
        return Ok(());
    }
    let mut stale: HashMap<u64, (String, Mail)> = HashMap::new();
    for (chat, _, raw) in gm.store.kept_of_kind("mail")? {
        let Ok(mail) = serde_json::from_slice::<Mail>(&raw) else {
            continue;
        };
        if mail.shape < SHAPE && mail.gmail_id != 0 {
            stale.insert(mail.gmail_id, (chat, mail));
        }
    }
    info!("reading {} kept mails again", stale.len());
    let gmail_ids: Vec<u64> = stale.keys().copied().collect();
    for batch in gmail_ids.chunks(REREAD_EVERY) {
        let rows = gm
            .with_session(async |session, _| {
                let uids = imap::search(session, &imap::any_of(batch)).await?;
                imap::fetch(
                    session,
                    &uid_set(&uids),
                    &format!("UID X-GM-THRID X-GM-MSGID BODY.PEEK[]<0.{REREAD_BYTES}>"),
                    "",
                )
                .await
            })
            .await?;
        let mut chats = HashSet::new();
        for row in rows {
            let Some((chat, was)) = stale.get(&row.gmail_id) else {
                continue;
            };
            let mut mail = Mail {
                text: gm
                    .kept(chat, &was.id)
                    .map(|kept| kept.text)
                    .unwrap_or_default(),
                ..was.clone()
            };
            let read = mail::read(&row.data, row.gmail_id, mail.ts)
                .filter(|_| row.data.len() < REREAD_BYTES);
            if let Some(read) = read {
                (mail.text, mail.html, mail.quote, mail.quote_html) =
                    (read.text, read.html, read.quote, read.quote_html);
                mail.shape = SHAPE;
                if gm
                    .store
                    .reread(chat, &mail.id, &mail.text, &serde_json::to_vec(&mail)?)?
                {
                    chats.insert(chat.clone());
                }
            }
            if !mail.from.is(&gm.address()) {
                people::note(gm, &mail, false)?;
            }
        }
        if let Some(bus) = gm.bus.get() {
            for chat in &chats {
                bus.history(chat).await;
            }
        }
    }
    gm.store.set_meta(READ_AS, &SHAPE.to_string())?;
    if let Some(bus) = gm.bus.get() {
        bus.history("").await;
    }
    Ok(())
}

/// How IMAP finds one mail by the id it has here.
fn criteria(message: &str) -> String {
    match message.strip_prefix(GMAIL_ID) {
        Some(gmail_id) => format!("X-GM-MSGID {gmail_id}"),
        None => format!("HEADER Message-ID {}", imap::quoted(message)),
    }
}

/// The UIDs of one mail (in All Mail: one, unless Gmail holds a copy twice).
pub(super) async fn uids_of(session: &mut Session, message: &str) -> Result<Vec<u32>> {
    let uids = imap::search(session, &criteria(message)).await?;
    if uids.is_empty() {
        bail!("Gmail has no such mail any more");
    }
    Ok(uids)
}

pub(super) async fn change_mail(gm: &Gm, message: &str, change: &str) -> Result<()> {
    gm.with_session(async |session, _| {
        let uids = uids_of(session, message).await?;
        imap::store(session, &uids, change).await
    })
    .await
}

pub(super) async fn change_thread(gm: &Gm, chat: &str, change: &str) -> Result<()> {
    gm.with_session(async |session, _| {
        let uids = imap::search(session, &format!("X-GM-THRID {chat}")).await?;
        imap::store(session, &uids, change).await
    })
    .await
}

/// Changes the thread's newest mail (marking a thread unread marks its last one).
pub(super) async fn change_newest(gm: &Gm, chat: &str, change: &str) -> Result<()> {
    gm.with_session(async |session, _| {
        let uids = imap::search(session, &format!("X-GM-THRID {chat}")).await?;
        imap::store(session, &uids[uids.len().saturating_sub(1)..], change).await
    })
    .await
}

pub(super) async fn trash_mail(gm: &Gm, message: &str) -> Result<()> {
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
