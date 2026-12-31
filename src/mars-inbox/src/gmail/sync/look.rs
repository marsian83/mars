use std::sync::atomic::Ordering;

use anyhow::{Error, Result};

use super::{Arrival, Refusals, Tail};
use crate::gmail::imap::{self, Folders, Session, THREADS, uid_set};
use crate::gmail::{Gm, drafts, labels};
use crate::lock::lock;

const FIRST_THREADS: usize = 100;
const SHOWN_EVERY: usize = 10;
const MODSEQ: &str = "modseq";
const NEWEST_UID: &str = "newest uid";
const VALIDITY: &str = "validity";

pub(crate) async fn look(gm: &Gm, arrival: Arrival) -> Result<Option<Error>> {
    let refused = gm
        .with_session(async |session, folders| {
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
            gm.holding_back.store(false, Ordering::Relaxed);
            let mut refusals = Refusals::remembered(&gm.store);
            if !same_folder {
                refusals = refusals.counted_from(newest);
            }
            match since {
                Some(since) if same_folder => {
                    changed_threads(gm, session, since, arrival, &mut refusals).await?;
                }
                _ => first_look(gm, session, folders, &mut refusals).await?,
            }
            let checked = drafts::check(gm, session, arrival, &mut refusals).await;
            refusals.remember(&gm.store)?;
            checked?;
            labels::refresh(gm, session).await?;
            Ok(refusals.first())
        })
        .await?;
    if let Some(bus) = gm.bus.get() {
        bus.unread_changed().await;
    }
    Ok(refused)
}

async fn inbox_threads(gm: &Gm, session: &mut Session) -> Result<Vec<u64>> {
    let criteria = lock(&gm.inbox).criteria();
    let mut found = imap::search(session, &criteria).await?;
    if lock(&gm.inbox).ran_short(&found) {
        let whole = lock(&gm.inbox).criteria();
        found = imap::search(session, &whole).await?;
    }
    let unknown = lock(&gm.inbox).unknown(&found);
    let rows = imap::fetch(session, &uid_set(&unknown), THREADS, "").await?;
    Ok(lock(&gm.inbox).slide(&found, rows.iter().map(|row| (row.uid, row.thread))))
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

async fn first_look(
    gm: &Gm,
    session: &mut Session,
    folders: &Folders,
    refusals: &mut Refusals,
) -> Result<()> {
    *lock(&gm.inbox) = Tail::default();
    let inbox = inbox_threads(gm, session).await?;
    let mut threads: Vec<u64> = inbox.iter().take(FIRST_THREADS).copied().collect();
    threads.extend(kept_threads_outside(gm, &inbox)?);
    for thread in refusals.waiting() {
        if !threads.contains(&thread) {
            threads.push(thread);
        }
    }
    for (looked, thread) in threads.into_iter().enumerate() {
        refusals
            .look_at(gm, session, thread, Arrival::Found)
            .await?;
        if looked % SHOWN_EVERY == SHOWN_EVERY - 1
            && let Some(bus) = gm.bus.get()
        {
            bus.history("").await;
        }
    }
    refusals.remember(&gm.store)?;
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
    refusals: &mut Refusals,
) -> Result<()> {
    let tracked = !lock(&gm.inbox).is_empty();
    let inbox = inbox_threads(gm, session).await?;
    if !tracked {
        let outside = kept_threads_outside(gm, &inbox)?;
        lock(&gm.inbox).has_left(outside);
    }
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
    lock(&gm.inbox).left().into_iter().for_each(&mut take);
    refusals.waiting().into_iter().for_each(&mut take);
    for thread in threads {
        refusals.look_at(gm, session, thread, arrival).await?;
    }
    refusals.remember(&gm.store)?;
    lock(&gm.inbox).all_looked_at();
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

#[cfg(test)]
mod tests;
