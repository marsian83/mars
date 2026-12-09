//! Drafts: the answer being written in a thread, or a new mail not sent yet, kept in Gmail
//! as a mail in Drafts (so it is there on the phone and the web too). A thread holds one
//! here: saving again replaces it, sending drops it. A draft is never one of a thread's
//! mails; the thread's `draft` holds its text, and a mail that is only a draft so far is a
//! thread of its own (kind "mail-draft").
//!
//! Gmail keeps a mail expunged from Drafts (or from All Mail) archived, or in the bin, as the
//! account's IMAP settings say: a draft replaced or dropped is moved to the bin and deleted
//! from there, so no copy of it is left anywhere.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Result, bail};

use super::imap::{self, Folders, Row, Session, WHOLE, uid_set};
use super::mail::{self, Mail};
use super::send::{self, Outgoing};
use super::sync::{Arrival, look_at_thread};
use super::{Gm, files};
use crate::bus::Draft;

/// Gmail files a mail appended to Drafts in All Mail at once, mostly: when it isn't the
/// newest there, it's searched for this many times, a second apart.
const FIND_TRIES: usize = 5;

/// Where the store notes which of Gmail's mails a thread's draft was read from.
pub fn meta_key(chat: &str) -> String {
    format!("draft:{chat}")
}

fn in_thread(chat: &str) -> String {
    format!("X-GM-THRID {chat} {}", imap::DRAFTS)
}

/// The thread has a draft, as far as the store knows.
pub fn has(gm: &Gm, chat: &str) -> bool {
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

/// Every draft in the account, against the drafts the store holds: a thread whose draft is
/// new, changed or gone (written, sent or thrown away on the phone or the web) is looked at
/// again. Two exchanges at most.
pub async fn check(gm: &Gm, session: &mut Session, arrival: Arrival) -> Result<()> {
    let uids = imap::search(session, imap::DRAFTS).await?;
    let rows = imap::fetch(session, &uid_set(&uids), "UID X-GM-THRID X-GM-MSGID", "").await?;
    let count = rows.len() as u32;
    let counted = std::mem::replace(&mut *gm.drafts.lock().unwrap(), count);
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
        look_at_thread(gm, session, thread, arrival).await?;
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

/// The thread's draft as Gmail has it (`newest`, of the thread's drafts), read when it
/// changed; none, and the thread's draft is gone. `alone`: the thread has no other mail.
pub async fn look_at_draft(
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
    let Some(draft) = whole
        .first()
        .and_then(|whole| mail::read(&whole.data, whole.gmail_id, chrono::Utc::now().timestamp()))
    else {
        return Ok(());
    };
    keep(gm, chat, &draft, alone)?;
    gm.store.set_meta(&key, &row.gmail_id.to_string())
}

/// Keeps a thread's draft: its text on the chat; and while the store holds nothing else of
/// the thread, the chat as its draft shows it (`alone`: a new mail, not an answer).
pub fn keep(gm: &Gm, chat: &str, draft: &Mail, alone: bool) -> Result<()> {
    gm.store.set_draft(chat, true, &draft.text)?;
    if gm.store.messages(chat, 0, 1)?.is_empty() {
        let archived = alone.then_some(true);
        gm.store.describe_chat(
            chat,
            true,
            Some(mail::thread_name(&draft.subject)),
            Some(0),
            None,
            archived,
        )?;
        gm.store
            .set_kind(chat, if alone { "mail-draft" } else { "mail" }, false)?;
        gm.store
            .set_last(chat, draft.ts, &format!("Draft: {}", draft.text))?;
    }
    Ok(())
}

/// The thread's draft as written, its attachments fetched as files.
pub async fn draft(gm: &Gm, chat: &str) -> Result<Option<Draft>> {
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

/// Makes or replaces the thread's draft (`chat` empty: a new mail's first save), and
/// answers the thread it lives in. An answer's To, Cc and subject are the answer's own (as
/// Reply makes them) unless given; addresses that aren't (yet) are left out.
pub async fn save(gm: &Gm, chat: &str, draft: &Draft) -> Result<String> {
    if draft.is_empty() {
        if !chat.is_empty() {
            drop(gm, chat).await?;
        }
        return Ok(chat.to_string());
    }
    let me = gm.address();
    let answers = (!chat.is_empty())
        .then(|| send::answered(gm, chat, &draft.message).ok())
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
    let outgoing = Outgoing {
        from: me,
        to,
        cc,
        bcc: typed(&draft.bcc),
        subject,
        answers,
        body: draft.text.clone(),
        files: send::attachments(&draft.files).await?,
    };
    let (built, id) = outgoing.build(true)?;
    let bytes = built.formatted();
    let (thread, gmail_id) = gm
        .with_session(async |session, folders| {
            if folders.drafts.is_empty() {
                bail!("this account has no Drafts folder");
            }
            let before = if chat.is_empty() {
                Vec::new()
            } else {
                imap::search(session, &in_thread(chat)).await?
            };
            imap::append(session, &folders.drafts, "(\\Draft \\Seen)", &bytes).await?;
            let made = appended(session, &id).await?;
            let replaced: Vec<u32> = before.into_iter().filter(|uid| *uid != made.uid).collect();
            for_good(session, folders, &replaced).await?;
            Ok((made.thread, made.gmail_id))
        })
        .await?;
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

/// Throws the thread's draft away (from Gmail, for good).
pub async fn drop(gm: &Gm, chat: &str) -> Result<()> {
    gm.with_session(async |session, folders| {
        let uids = imap::search(session, &in_thread(chat)).await?;
        for_good(session, folders, &uids).await
    })
    .await?;
    forget(gm, chat).await
}

/// The thread's draft gone from the store too; a mail that was only a draft goes with it.
async fn forget(gm: &Gm, chat: &str) -> Result<()> {
    gm.store.set_meta(&meta_key(chat), "")?;
    if gm.store.kind(chat) == "mail-draft" {
        gm.fresh.lock().unwrap().remove(chat);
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

/// A mail just appended, as All Mail has it.
struct Appended {
    uid: u32,
    thread: u64,
    gmail_id: u64,
}

const FOUND: &str = "UID X-GM-THRID X-GM-MSGID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]";

/// The draft just appended (by its Message-ID, `id`): the newest mail in All Mail, else
/// searched for.
async fn appended(session: &mut Session, id: &str) -> Result<Appended> {
    imap::noop(session).await?;
    let is_it = |row: &Row| mail::id_in_header(&row.data, row.gmail_id) == id;
    let found = |row: &Row| Appended {
        uid: row.uid,
        thread: row.thread,
        gmail_id: row.gmail_id,
    };
    if let Some(row) = imap::fetch(session, "*", FOUND, "")
        .await?
        .iter()
        .find(|row| is_it(row))
    {
        return Ok(found(row));
    }
    for _ in 0..FIND_TRIES {
        let uids =
            imap::search(session, &format!("HEADER Message-ID {}", imap::quoted(id))).await?;
        if let Some(row) = imap::fetch(session, &uid_set(&uids), FOUND, "")
            .await?
            .iter()
            .find(|row| is_it(row))
        {
            return Ok(found(row));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    bail!("Gmail didn't file the draft")
}

/// Deletes mails (All Mail's `uids`) for good: into the bin, then out of it, only those.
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
