use crate::lock::lock;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Result, bail};

use super::imap::{self, Folders, Row, Session, WHOLE, uid_set};
use super::mail::{self, Mail};
use super::send::{self, Outgoing};
use super::sync::{Arrival, Refusals};
use super::{Gm, files, reading};
use crate::bus::Draft;
use crate::store::ChatFacts;

const FIND_TRIES: usize = 5;
const FIND_EVERY: Duration = Duration::from_secs(1);

pub(super) fn meta_key(chat: &str) -> String {
    format!("draft:{chat}")
}

fn in_thread(chat: &str) -> String {
    format!("X-GM-THRID {chat} {}", imap::DRAFTS)
}

pub(super) fn has(gm: &Gm, chat: &str) -> bool {
    gm.store
        .chat(chat)
        .ok()
        .flatten()
        .is_some_and(|found| !found.draft.is_empty())
        || gm
            .store
            .meta(&meta_key(chat))
            .is_some_and(|id| !id.is_empty())
}

pub(super) async fn check(
    gm: &Gm,
    session: &mut Session,
    arrival: Arrival,
    refusals: &mut Refusals,
) -> Result<()> {
    let uids = imap::search(session, imap::DRAFTS).await?;
    let rows = imap::fetch(session, &uid_set(&uids), "UID X-GM-THRID X-GM-MSGID", "").await?;
    let count = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    let counted = std::mem::replace(&mut *lock(&gm.drafts), count);
    let mut newest: HashMap<u64, &Row> = HashMap::new();
    for row in &rows {
        if newest
            .get(&row.thread)
            .is_none_or(|kept| kept.uid < row.uid)
        {
            newest.insert(row.thread, row);
        }
    }
    let held: HashSet<String> = gm
        .store
        .every_chat()?
        .into_iter()
        .filter(|chat| !chat.draft.is_empty())
        .map(|chat| chat.id)
        .collect();
    let mut threads: Vec<u64> = newest
        .values()
        .filter(|row| {
            gm.store.meta(&meta_key(&row.thread.to_string())) != Some(row.gmail_id.to_string())
        })
        .map(|row| row.thread)
        .collect();
    threads.extend(
        held.iter()
            .filter_map(|chat| chat.parse::<u64>().ok())
            .filter(|thread| !newest.contains_key(thread)),
    );
    for thread in threads {
        refusals.look_at(gm, session, thread, arrival).await?;
        if arrival == Arrival::Live
            && let Some(bus) = gm.bus.get()
        {
            bus.history(&thread.to_string()).await;
        }
    }
    if counted != count
        && let Some(bus) = gm.bus.get()
    {
        bus.history("").await;
    }
    Ok(())
}

pub(super) async fn look_at_draft(
    gm: &Gm,
    session: &mut Session,
    chat: &str,
    newest: Option<&Row>,
    alone: bool,
) -> Result<()> {
    let key = meta_key(chat);
    let Some(row) = newest else {
        if has(gm, chat) {
            gm.store.set_draft(chat, true, "")?;
            gm.store.set_meta(&key, "")?;
        }
        return Ok(());
    };
    if gm.store.meta(&key) == Some(row.gmail_id.to_string()) {
        return Ok(());
    }
    let whole = imap::fetch(session, &row.uid.to_string(), WHOLE, "").await?;
    let Some(whole) = whole.first() else {
        return Ok(());
    };
    let Some(draft) = reading::read(&gm.store, whole, chrono::Utc::now().timestamp())? else {
        return Ok(());
    };
    keep(gm, chat, &draft, alone)?;
    gm.store.set_meta(&key, &row.gmail_id.to_string())
}

pub(super) fn keep(gm: &Gm, chat: &str, draft: &Mail, alone: bool) -> Result<()> {
    if draft.headers_only {
        return Ok(());
    }
    gm.store.set_draft(chat, true, &draft.text)?;
    if gm.store.messages(chat, 0, 1)?.is_empty() {
        let archived = alone.then_some(true);
        gm.store.describe_chat(
            chat,
            true,
            ChatFacts {
                name: Some(mail::thread_name(&draft.subject)),
                unread: Some(0),
                archived,
                ..ChatFacts::default()
            },
        )?;
        gm.store
            .set_kind(chat, if alone { "mail-draft" } else { "mail" }, false)?;
        gm.store
            .set_last(chat, draft.ts, &format!("Draft: {}", draft.text))?;
    }
    Ok(())
}

pub(super) async fn draft(gm: &Gm, chat: &str) -> Result<Option<Draft>> {
    let found = gm
        .with_session(async |session, _| {
            let uids = imap::search(session, &in_thread(chat)).await?;
            let Some(newest) = uids.last() else {
                return Ok(None);
            };
            Ok(imap::fetch(session, &newest.to_string(), WHOLE, "")
                .await?
                .into_iter()
                .next())
        })
        .await?;
    let Some(row) = found else { return Ok(None) };
    let Some(written) = mail::read(&row.data, row.gmail_id, chrono::Utc::now().timestamp()) else {
        return Ok(None);
    };
    let files = files::keep_attachments(gm, &written.id, &row.data, &written.attachments).await?;
    let answered = written
        .references
        .last()
        .and_then(|id| gm.kept(chat, id).ok());
    let everyone = answered.as_ref().is_some_and(|answered| {
        let (to, cc) = send::recipients(answered, &gm.address(), false);
        written.to.len() + written.cc.len() > to.len() + cc.len()
    });
    let lines = |people: &[mail::Person]| people.iter().map(mail::Person::line).collect();
    Ok(Some(Draft {
        message: answered.map(|answered| answered.id).unwrap_or_default(),
        everyone,
        to: lines(&written.to),
        cc: lines(&written.cc),
        bcc: lines(&written.bcc),
        subject: written.subject,
        text: written.text,
        files,
    }))
}

pub(super) async fn save(gm: &Gm, chat: &str, draft: &Draft) -> Result<String> {
    if draft.is_empty() {
        if !chat.is_empty() {
            drop(gm, chat).await?;
        }
        return Ok(chat.to_string());
    }
    let outgoing = outgoing_of(gm, chat, draft).await?;
    let (built, id) = outgoing.build(true)?;
    let (thread, gmail_id) = file_in_drafts(gm, chat, &built.formatted(), &id).await?;
    let lives_in = thread.to_string();
    let kept = Mail {
        subject: outgoing.subject,
        text: draft.text.clone(),
        ts: chrono::Utc::now().timestamp(),
        ..Mail::default()
    };
    keep(gm, &lives_in, &kept, outgoing.answers.is_none())?;
    gm.store
        .set_meta(&meta_key(&lives_in), &gmail_id.to_string())?;
    if !chat.is_empty() && chat != lives_in {
        forget(gm, chat).await?;
    }
    gm.chat_changed(&lives_in).await;
    if chat != lives_in
        && let Some(bus) = gm.bus.get()
    {
        bus.history("").await;
    }
    Ok(lives_in)
}

async fn outgoing_of(gm: &Gm, chat: &str, draft: &Draft) -> Result<Outgoing> {
    let me = gm.address();
    let answers = (!chat.is_empty())
        .then(|| send::mail_to_answer(gm, chat, &draft.message).ok())
        .flatten();
    let typed = |lines: &[String]| -> Vec<mail::Person> {
        lines
            .iter()
            .filter_map(|line| send::person(line).ok())
            .collect()
    };
    let (mut to, mut cc) = (typed(&draft.to), typed(&draft.cc));
    let mut subject = draft.subject.trim().to_string();
    if let Some(answered) = &answers {
        if draft.to.is_empty() && draft.cc.is_empty() {
            (to, cc) = send::recipients(answered, &me, draft.everyone);
        }
        if subject.is_empty() {
            subject = send::subject_of(answered);
        }
    }
    Ok(Outgoing {
        from: me,
        to,
        cc,
        bcc: typed(&draft.bcc),
        subject,
        answers,
        body: draft.text.clone(),
        files: send::attachments(&draft.files).await?,
    })
}

async fn file_in_drafts(gm: &Gm, chat: &str, bytes: &[u8], id: &str) -> Result<(u64, u64)> {
    gm.with_session(async |session, folders| {
        if folders.drafts.is_empty() {
            bail!("this account has no Drafts folder");
        }
        let before = if chat.is_empty() {
            Vec::new()
        } else {
            imap::search(session, &in_thread(chat)).await?
        };
        imap::append(session, &folders.drafts, "(\\Draft \\Seen)", bytes).await?;
        let made = appended(session, id).await?;
        let replaced: Vec<u32> = before.into_iter().filter(|uid| *uid != made.uid).collect();
        for_good(session, folders, &replaced).await?;
        Ok((made.thread, made.gmail_id))
    })
    .await
}

pub(super) async fn drop(gm: &Gm, chat: &str) -> Result<()> {
    gm.with_session(async |session, folders| {
        let uids = imap::search(session, &in_thread(chat)).await?;
        for_good(session, folders, &uids).await
    })
    .await?;
    forget(gm, chat).await
}

async fn forget(gm: &Gm, chat: &str) -> Result<()> {
    gm.store.set_meta(&meta_key(chat), "")?;
    if gm.store.kind(chat) == "mail-draft" {
        lock(&gm.fresh).remove(chat);
        gm.store.delete_chat(chat)?;
        if let Some(bus) = gm.bus.get() {
            bus.history("").await;
        }
    } else if gm.store.chat(chat)?.is_some() {
        gm.store.set_draft(chat, true, "")?;
        gm.chat_changed(chat).await;
    }
    Ok(())
}

struct Appended {
    uid: u32,
    thread: u64,
    gmail_id: u64,
}

const APPENDED_FIELDS: &str = "UID X-GM-THRID X-GM-MSGID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]";

async fn appended(session: &mut Session, id: &str) -> Result<Appended> {
    imap::noop(session).await?;
    let is_it = |row: &Row| mail::id_in_header(&row.data, row.gmail_id) == id;
    let found = |row: &Row| Appended {
        uid: row.uid,
        thread: row.thread,
        gmail_id: row.gmail_id,
    };
    if let Some(row) = imap::fetch(session, "*", APPENDED_FIELDS, "")
        .await?
        .iter()
        .find(|row| is_it(row))
    {
        return Ok(found(row));
    }
    for _ in 0..FIND_TRIES {
        let uids =
            imap::search(session, &format!("HEADER Message-ID {}", imap::quoted(id))).await?;
        if let Some(row) = imap::fetch(session, &uid_set(&uids), APPENDED_FIELDS, "")
            .await?
            .iter()
            .find(|row| is_it(row))
        {
            return Ok(found(row));
        }
        tokio::time::sleep(FIND_EVERY).await;
    }
    bail!("Gmail didn't file the draft")
}

async fn for_good(session: &mut Session, folders: &Folders, uids: &[u32]) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    if folders.trash.is_empty() {
        bail!("this account has no bin");
    }
    let gmail_ids: Vec<u64> = imap::fetch(session, &uid_set(uids), "UID X-GM-THRID X-GM-MSGID", "")
        .await?
        .iter()
        .map(|row| row.gmail_id)
        .collect();
    imap::move_to(session, uids, &folders.trash).await?;
    if gmail_ids.is_empty() {
        return Ok(());
    }
    imap::in_folder(session, folders, &folders.trash, async |session| {
        let binned = imap::search(session, &imap::any_of(&gmail_ids)).await?;
        imap::expunge(session, &binned).await
    })
    .await
}
