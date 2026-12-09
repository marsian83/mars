//! Gmail's own search, and its folders (labels): threads found are brought into the store
//! shallow, the newest found mail of each, in a few exchanges however many there are (a
//! thread looked at whole takes four). A thread is looked at whole once it's opened.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use log::warn;

use super::imap::{self, Folders, Row, Session, uid_set};
use super::mail;
use super::sync::{Arrival, keep, look_at_thread};
use super::{Gm, drafts, labels};
use crate::store::Chat;

/// The most threads one search or folder brings.
const MOST: usize = 100;
/// Mails looked at per thread wanted: a search finds every mail of a long thread.
const MAILS_PER_THREAD: usize = 4;

/// The threads Gmail's search (as typed in its search box) finds, the newest first.
pub async fn find_chats(gm: &Gm, query: &str, limit: u32) -> Result<Vec<Chat>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    threads(gm, &imap::gmail_search(query.trim()), limit).await
}

/// A folder's threads (Starred, Sent, Drafts, Important, a label), the newest first.
pub async fn folder_chats(gm: &Gm, folder: u32, limit: u32) -> Result<Vec<Chat>> {
    let Some(criteria) = labels::criteria(&gm.folders(), folder) else {
        return Ok(Vec::new());
    };
    threads(gm, &criteria, limit).await
}

async fn threads(gm: &Gm, criteria: &str, limit: u32) -> Result<Vec<Chat>> {
    let limit = (limit as usize).clamp(1, MOST);
    let found = gm
        .with_session(async |session, folders| {
            bring_in(gm, session, folders, criteria, limit).await
        })
        .await?;
    let mut chats = Vec::new();
    for thread in found {
        if let Some(chat) = gm.store.chat(&thread.to_string())? {
            chats.push(chat);
        }
    }
    Ok(chats)
}

/// Searches, and brings in the threads the store lacks: one search, one fetch of where the
/// newest found mails are, one fetch of the newest of each new thread, one search of which
/// are in Primary.
async fn bring_in(
    gm: &Gm,
    session: &mut Session,
    folders: &Folders,
    criteria: &str,
    limit: usize,
) -> Result<Vec<u64>> {
    let uids = imap::search(session, criteria).await?;
    let newest = &uids[uids.len().saturating_sub(limit * MAILS_PER_THREAD)..];
    let rows = imap::fetch(session, &uid_set(newest), imap::CHANGES, "").await?;
    let threads = by_thread(&rows, limit);
    let mut unknown: Vec<u32> = Vec::new();
    for (thread, found) in &threads {
        if gm.store.chat(&thread.to_string())?.is_none() {
            let newest = found.iter().find(|row| !row.draft).unwrap_or(&found[0]);
            unknown.push(newest.uid);
        }
    }
    unknown.sort_unstable();
    if !unknown.is_empty() {
        let wanted = uid_set(&unknown);
        let fetched = imap::fetch(session, &wanted, &imap::SHALLOW, "").await?;
        let primary: HashSet<u32> = imap::search(
            session,
            &format!("UID {wanted} {}", imap::gmail_search("category:primary")),
        )
        .await?
        .into_iter()
        .collect();
        let of_thread: HashMap<u64, &Vec<&Row>> = threads
            .iter()
            .map(|(thread, found)| (*thread, found))
            .collect();
        for row in &fetched {
            let thread = of_thread
                .get(&row.thread)
                .map_or(&[][..], |found| found.as_slice());
            keep_shallow(gm, row, thread, primary.contains(&row.uid), folders)?;
        }
    }
    Ok(threads.into_iter().map(|(thread, _)| thread).collect())
}

/// The found mails' threads, the one with the newest mail first, each with its found mails
/// (the newest first); at most `limit` threads.
fn by_thread(rows: &[Row], limit: usize) -> Vec<(u64, Vec<&Row>)> {
    let mut newest_first: Vec<&Row> = rows.iter().collect();
    newest_first.sort_by_key(|row| std::cmp::Reverse(row.uid));
    let mut threads: Vec<(u64, Vec<&Row>)> = Vec::new();
    for row in newest_first {
        match threads.iter().position(|(thread, _)| *thread == row.thread) {
            Some(at) => threads[at].1.push(row),
            None if threads.len() < limit => threads.push((row.thread, vec![row])),
            None => {}
        }
    }
    threads
}

/// Keeps a thread found, as far as its found mails tell: the newest (`whole`, its start),
/// whether it's read, starred, in the inbox, in Primary, its labels; or its draft.
fn keep_shallow(
    gm: &Gm,
    whole: &Row,
    thread: &[&Row],
    primary: bool,
    folders: &Folders,
) -> Result<()> {
    let chat = whole.thread.to_string();
    let Some(mut found) = mail::read(&whole.data, whole.gmail_id, chrono::Utc::now().timestamp())
    else {
        return Ok(());
    };
    found.shallow = true;
    found.partial = whole.data.len() >= imap::PARTIAL;
    let in_inbox = thread.iter().any(|row| row.in_inbox());
    if whole.draft {
        drafts::keep(gm, &chat, &found, found.references.is_empty())?;
        gm.store
            .set_meta(&drafts::meta_key(&chat), &whole.gmail_id.to_string())?;
    } else {
        let mine = found.from.is(&gm.address());
        keep(gm, &chat, &found, mine)?;
        gm.store.set_starred(&chat, &found.id, whole.flagged)?;
        let unread = thread.iter().filter(|row| !row.seen && !row.draft).count() as u32;
        gm.store
            .describe_chat(&chat, true, None, Some(unread), None, Some(!in_inbox))?;
        gm.store.set_kind(&chat, "mail", false)?;
    }
    gm.store.set_stranger(&chat, !primary)?;
    let mails = thread.iter().copied().filter(|row| !row.draft);
    gm.store
        .set_labels(&chat, &labels::of_thread(mails, folders))?;
    Ok(())
}

/// The thread opened (or listed) is one the store holds only a part of: it's looked at
/// whole as soon as the working connection is free (each thread asked about once a run: a
/// thread the store holds whole stays so, the changes look sees to that).
pub fn want(gm: &Gm, chat: &str) {
    let first_time = !chat.is_empty() && gm.looked.lock().unwrap().insert(chat.to_string());
    if first_time && partly_here(gm, chat) {
        gm.wanted.lock().unwrap().push(chat.to_string());
        gm.want.notify_one();
    }
}

/// Some of the thread's mails came from a search (or only its start did, or they were read
/// before mails were read as now), or only its draft is here.
fn partly_here(gm: &Gm, chat: &str) -> bool {
    let Ok(messages) = gm.store.messages(chat, 0, u32::MAX) else {
        return false;
    };
    if messages.is_empty() {
        return gm.store.kind(chat) == "mail";
    }
    messages.iter().any(|shown| {
        gm.kept(chat, &shown.id)
            .is_ok_and(|kept| kept.shallow || kept.stale())
    })
}

/// Looks at the threads wanted whole; each announces History(chat) when it's in.
pub async fn look_wanted(gm: &Gm) {
    let wanted = std::mem::take(&mut *gm.wanted.lock().unwrap());
    for chat in wanted {
        let Ok(thread) = chat.parse::<u64>() else {
            continue;
        };
        let looked = gm
            .with_session(async |session, _| {
                look_at_thread(gm, session, thread, Arrival::Found).await
            })
            .await;
        if let Err(e) = looked {
            warn!("looking at thread {chat} whole: {e:#}");
            gm.looked.lock().unwrap().remove(&chat);
            continue;
        }
        if let Some(bus) = gm.bus.get() {
            bus.history(&chat).await;
        }
        gm.chat_changed(&chat).await;
    }
}

#[cfg(test)]
mod tests {
    use super::{Row, by_thread};

    fn row(uid: u32, thread: u64) -> Row {
        Row {
            uid,
            thread,
            ..Row::default()
        }
    }

    #[test]
    fn found_mails_go_by_thread_the_newest_first() {
        let rows = [row(10, 1), row(11, 2), row(12, 1), row(13, 3), row(9, 4)];
        let threads = by_thread(&rows, 3);
        let order: Vec<u64> = threads.iter().map(|(thread, _)| *thread).collect();
        assert_eq!(order, [3, 1, 2]);
        let uids: Vec<u32> = threads[1].1.iter().map(|row| row.uid).collect();
        assert_eq!(uids, [12, 10]);
    }
}
