use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use anyhow::{Error, Result};

use super::Arrival;
use crate::gmail::imap::{self, Declined, OUTLINE, Row, Session, WHOLE, uid_set};
use crate::gmail::mail::{self, Mail};
use crate::gmail::{Gm, drafts, labels, notes, people, reading};
use crate::lock::lock;
use crate::store::{ChatFacts, Message, Shown, status};

const REFUSED_IN_A_ROW: usize = 3;

struct Outline {
    unsent: Vec<Row>,
    rows: Vec<Row>,
    primary: bool,
    in_inbox: bool,
}

impl Outline {
    async fn fetch(session: &mut Session, thread: u64, uids: &[u32]) -> Result<Self> {
        let (unsent, rows): (Vec<Row>, Vec<Row>) =
            imap::fetch(session, &uid_set(uids), OUTLINE, "")
                .await?
                .into_iter()
                .partition(|row| row.draft);
        let primary = !rows.is_empty() && is_primary(session, thread).await?;
        let in_inbox = rows.iter().any(Row::in_inbox);
        Ok(Self {
            unsent,
            rows,
            primary,
            in_inbox,
        })
    }

    fn ids(&self) -> Vec<(String, &Row)> {
        self.rows
            .iter()
            .map(|row| (mail::id_in_header(&row.data, row.gmail_id), row))
            .collect()
    }
}

struct Look<'a> {
    gm: &'a Gm,
    chat: &'a str,
    arrival: Arrival,
    kept: HashMap<String, Shown>,
}

pub(crate) async fn look_at_thread(
    gm: &Gm,
    session: &mut Session,
    thread: u64,
    arrival: Arrival,
) -> Result<()> {
    let chat = thread.to_string();
    let uids = imap::search(session, &format!("X-GM-THRID {thread}")).await?;
    if uids.is_empty() {
        return forget_thread(gm, &chat).await;
    }
    let outline = Outline::fetch(session, thread, &uids).await?;
    let ids = outline.ids();
    let kept = gm
        .store
        .messages(&chat, 0, u32::MAX)?
        .into_iter()
        .map(|shown| (shown.id.clone(), shown))
        .collect();
    let look = Look {
        gm,
        chat: &chat,
        arrival,
        kept,
    };
    let stale = look.remember_fresh_and_find_stale()?;
    let missing: Vec<u32> = ids
        .iter()
        .filter(|(id, _)| !look.kept.contains_key(id) || stale.contains(id))
        .map(|(_, row)| row.uid)
        .collect();
    let bodies = declined(look.keep_missing(session, &missing, &outline).await)?;
    if bodies.is_some() && gm.store.messages(&chat, 0, 1)?.is_empty() {
        return bodies.map_or(Ok(()), Err);
    }
    look.sync_marks(&ids).await?;
    look.forget_gone(&ids).await?;
    let draft = look.refresh_chat(session, &outline).await?;
    bodies.or(draft).map_or(Ok(()), Err)
}

fn declined(done: Result<()>) -> Result<Option<Error>> {
    match done {
        Ok(()) => Ok(None),
        Err(e) if e.is::<Declined>() => Ok(Some(e)),
        Err(e) => Err(e),
    }
}

async fn forget_thread(gm: &Gm, chat: &str) -> Result<()> {
    lock(&gm.fresh).remove(chat);
    gm.store.delete_chat(chat)?;
    gm.store.set_meta(&drafts::meta_key(chat), "")?;
    gm.notes.forget(chat).await;
    if let Some(bus) = gm.bus.get() {
        bus.history("").await;
    }
    Ok(())
}

async fn is_primary(session: &mut Session, thread: u64) -> Result<bool> {
    let found = imap::search(
        session,
        &format!(
            "X-GM-THRID {thread} {}",
            imap::gmail_search("category:primary")
        ),
    )
    .await?;
    Ok(!found.is_empty())
}

impl Look<'_> {
    fn remember_fresh_and_find_stale(&self) -> Result<HashSet<String>> {
        let (gm, chat) = (self.gm, self.chat);
        let mut stale = HashSet::new();
        let known = lock(&gm.fresh).get(chat).cloned().unwrap_or_default();
        let mut fresh = HashSet::new();
        for id in self.kept.keys() {
            if known.contains(id) {
                fresh.insert(id.clone());
                continue;
            }
            let Ok(mut mail) = gm.kept(chat, id) else {
                continue;
            };
            if mail.stale() {
                stale.insert(id.clone());
            } else {
                if mail.shallow {
                    mail.shallow = false;
                    gm.store.set_raw(chat, id, &serde_json::to_vec(&mail)?)?;
                }
                fresh.insert(id.clone());
            }
        }
        lock(&gm.fresh).insert(chat.to_string(), fresh);
        Ok(stale)
    }

    async fn keep_missing(
        &self,
        session: &mut Session,
        missing: &[u32],
        outline: &Outline,
    ) -> Result<()> {
        match imap::fetch(session, &uid_set(missing), WHOLE, "").await {
            Ok(rows) => {
                if !missing.is_empty() {
                    self.gm.holding_back.store(false, Ordering::Relaxed);
                }
                return self.keep_whole(rows, outline).await;
            }
            Err(e)
                if e.is::<Declined>()
                    && missing.len() > 1
                    && !self.gm.holding_back.load(Ordering::Relaxed) => {}
            Err(e) => return Err(e),
        }
        let mut good = Vec::new();
        let mut in_a_row = 0;
        let mut fetched = Ok(());
        for uid in missing.iter().rev() {
            match imap::fetch(session, &uid.to_string(), WHOLE, "").await {
                Ok(rows) => {
                    good.extend(rows);
                    in_a_row = 0;
                }
                Err(e) => {
                    let lost = !e.is::<Declined>();
                    fetched = Err(e);
                    in_a_row += 1;
                    if lost || in_a_row == REFUSED_IN_A_ROW {
                        break;
                    }
                }
            }
        }
        self.gm
            .holding_back
            .store(in_a_row == REFUSED_IN_A_ROW, Ordering::Relaxed);
        good.reverse();
        self.keep_whole(good, outline).await?;
        fetched
    }

    async fn keep_whole(&self, rows: Vec<Row>, outline: &Outline) -> Result<()> {
        let (gm, chat) = (self.gm, self.chat);
        let live = self.arrival == Arrival::Live;
        for whole in rows {
            let Some(mail) = reading::read(&gm.store, &whole, chrono::Utc::now().timestamp())?
            else {
                continue;
            };
            if self.kept.contains_key(&mail.id) {
                gm.store
                    .reread(chat, &mail.id, &mail.text, &serde_json::to_vec(&mail)?)?;
                if live {
                    gm.announce(chat, &mail.id).await;
                }
                continue;
            }
            let mine = mail.from.is(&gm.address());
            if !keep(gm, chat, &mail, mine)? {
                continue;
            }
            gm.store.set_starred(chat, &mail.id, whole.flagged)?;
            if live {
                gm.announce(chat, &mail.id).await;
            }
            let arrived = whole.uid > gm.arrived_after.load(Ordering::Relaxed);
            if live
                && arrived
                && !mine
                && !whole.seen
                && outline.primary
                && outline.in_inbox
                && !gm.on_screen(chat)
            {
                notes::show(gm, chat, &mail).await;
            }
        }
        Ok(())
    }

    async fn sync_marks(&self, ids: &[(String, &Row)]) -> Result<()> {
        let (gm, chat) = (self.gm, self.chat);
        for (id, row) in ids {
            let Some(shown) = self.kept.get(id) else {
                continue;
            };
            if shown.starred != row.flagged
                && gm.store.set_starred(chat, id, row.flagged)?
                && self.arrival == Arrival::Live
            {
                gm.announce(chat, id).await;
            }
            if shown.me {
                note_gmail_id(gm, chat, id, row.gmail_id)?;
            }
        }
        Ok(())
    }

    async fn forget_gone(&self, ids: &[(String, &Row)]) -> Result<()> {
        let (gm, chat) = (self.gm, self.chat);
        let here: HashSet<&str> = ids.iter().map(|(id, _)| id.as_str()).collect();
        for id in self.kept.keys().filter(|id| !here.contains(id.as_str())) {
            if gm.kept(chat, id)?.gmail_id == 0 {
                continue;
            }
            lock(&gm.fresh).remove(chat);
            if !gm.store.delete_message(chat, id)? || self.arrival == Arrival::Found {
                continue;
            }
            if let Some(bus) = gm.bus.get() {
                bus.deleted(chat, id).await;
            }
        }
        Ok(())
    }

    async fn refresh_chat(
        &self,
        session: &mut Session,
        outline: &Outline,
    ) -> Result<Option<Error>> {
        let (gm, chat) = (self.gm, self.chat);
        let rows = &outline.rows;
        let newest_draft = outline.unsent.iter().max_by_key(|row| row.uid);
        let draft = declined(
            drafts::look_at_draft(gm, session, chat, newest_draft, rows.is_empty()).await,
        )?;
        gm.store
            .set_labels(chat, &labels::of_thread(rows, &gm.folders()))?;
        if !rows.is_empty() {
            let unread = rows.iter().filter(|row| !row.seen).count();
            let unread = u32::try_from(unread).unwrap_or(u32::MAX);
            gm.store.describe_chat(
                chat,
                true,
                ChatFacts {
                    unread: Some(unread),
                    archived: Some(!outline.in_inbox),
                    ..ChatFacts::default()
                },
            )?;
            gm.store.set_kind(chat, "mail", false)?;
            gm.store.set_stranger(chat, !outline.primary)?;
            gm.store.refresh_last(chat)?;
        }
        if rows.is_empty() || unread_or_out(rows, outline.in_inbox) {
            gm.notes.forget(chat).await;
        }
        if self.arrival == Arrival::Live {
            gm.chat_changed(chat).await;
        }
        Ok(draft)
    }
}

fn unread_or_out(rows: &[Row], in_inbox: bool) -> bool {
    rows.iter().all(|row| row.seen) || !in_inbox
}

pub(crate) fn keep(gm: &Gm, chat: &str, mail: &Mail, mine: bool) -> Result<bool> {
    let raw = serde_json::to_vec(mail)?;
    let kept = gm.store.add_message(
        Message {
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
            ChatFacts::named(Some(mail::thread_name(&mail.subject))),
        )?;
    }
    if kept {
        people::note(gm, mail, mine)?;
    }
    Ok(kept)
}

fn note_gmail_id(gm: &Gm, chat: &str, id: &str, gmail_id: u64) -> Result<()> {
    let mut mail = gm.kept(chat, id)?;
    if mail.gmail_id == 0 {
        mail.gmail_id = gmail_id;
        gm.store.set_raw(chat, id, &serde_json::to_vec(&mail)?)?;
    }
    Ok(())
}
