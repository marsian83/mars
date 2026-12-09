use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use anyhow::Result;

use super::Arrival;
use super::thread::look_at_thread;
use crate::gmail::imap::{self, Folders, Session, THREADS, uid_set};
use crate::gmail::{Gm, drafts, labels};
use crate::lock::lock;

const FIRST_THREADS: usize = 100;
const INBOX_TAIL: usize = 1000;
const SHOWN_EVERY: usize = 10;
const MODSEQ: &str = "modseq";
const NEWEST_UID: &str = "newest uid";
const VALIDITY: &str = "validity";

pub(crate) async fn look(gm: &Gm, arrival: Arrival) -> Result<()> {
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

async fn inbox_threads(gm: &Gm, session: &mut Session) -> Result<(Vec<u64>, HashSet<u64>)> {
    let inbox = imap::search(session, &imap::gmail_search("in:inbox")).await?;
    let tail = &inbox[inbox.len().saturating_sub(INBOX_TAIL)..];
    let unknown: Vec<u32> = {
        let known = lock(&gm.inbox);
        tail.iter()
            .filter(|uid| !known.contains_key(uid))
            .copied()
            .collect()
    };
    let found = imap::fetch(session, &uid_set(&unknown), THREADS, "").await?;
    let mut known = lock(&gm.inbox);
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

fn kept_threads_outside(gm: &Gm, inbox: &[u64]) -> Result<Vec<u64>> {
    let mut threads = Vec::new();
    for chat in gm.store.every_chat()? {
        if let Ok(thread) = chat.id.parse::<u64>()
            && !chat.archived
            && !inbox.contains(&thread)
        {
            threads.push(thread);
        }
    }
    Ok(threads)
}

async fn first_look(gm: &Gm, session: &mut Session, folders: &Folders) -> Result<()> {
    lock(&gm.inbox).clear();
    let (inbox, _) = inbox_threads(gm, session).await?;
    let mut threads: Vec<u64> = inbox.iter().take(FIRST_THREADS).copied().collect();
    threads.extend(kept_threads_outside(gm, &inbox)?);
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
    let tracked = !lock(&gm.inbox).is_empty();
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
        kept_threads_outside(gm, &inbox)?
            .into_iter()
            .for_each(&mut take);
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
