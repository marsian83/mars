use std::collections::{HashMap, HashSet};

use anyhow::Result;
use log::info;

use crate::gmail::imap::{self, Row, uid_set};
use crate::gmail::mail::{self, Mail, SHAPE};
use crate::gmail::{Gm, people};

const READ_AS: &str = "shape";
const REREAD_EVERY: usize = 50;
const REREAD_BYTES: usize = 256 * 1024;

type Stale = HashMap<u64, (String, Mail)>;

pub(crate) async fn reread(gm: &Gm) -> Result<()> {
    if gm
        .store
        .meta(READ_AS)
        .is_some_and(|shape| shape == SHAPE.to_string())
    {
        return Ok(());
    }
    let stale = stale_mails(gm)?;
    info!("reading {} kept mails again", stale.len());
    let gmail_ids: Vec<u64> = stale.keys().copied().collect();
    for batch in gmail_ids.chunks(REREAD_EVERY) {
        let rows = fetch_texts(gm, batch).await?;
        let mut chats = HashSet::new();
        for row in rows {
            let Some((chat, was)) = stale.get(&row.gmail_id) else {
                continue;
            };
            if read_again(gm, chat, was, &row)? {
                chats.insert(chat.clone());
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

fn stale_mails(gm: &Gm) -> Result<Stale> {
    let mut stale: Stale = HashMap::new();
    for (chat, _, raw) in gm.store.kept_of_kind("mail")? {
        let Ok(mail) = serde_json::from_slice::<Mail>(&raw) else {
            continue;
        };
        if mail.shape < SHAPE && mail.gmail_id != 0 {
            stale.insert(mail.gmail_id, (chat, mail));
        }
    }
    Ok(stale)
}

async fn fetch_texts(gm: &Gm, gmail_ids: &[u64]) -> Result<Vec<Row>> {
    gm.with_session(async |session, _| {
        let uids = imap::search(session, &imap::any_of(gmail_ids)).await?;
        imap::fetch(
            session,
            &uid_set(&uids),
            &format!("UID X-GM-THRID X-GM-MSGID BODY.PEEK[]<0.{REREAD_BYTES}>"),
            "",
        )
        .await
    })
    .await
}

fn read_again(gm: &Gm, chat: &str, was: &Mail, row: &Row) -> Result<bool> {
    let mut mail = Mail {
        text: gm
            .kept(chat, &was.id)
            .map(|kept| kept.text)
            .unwrap_or_default(),
        ..was.clone()
    };
    let mut changed = false;
    let read =
        mail::read(&row.data, row.gmail_id, mail.ts).filter(|_| row.data.len() < REREAD_BYTES);
    if let Some(read) = read {
        (mail.text, mail.html, mail.quote, mail.quote_html) =
            (read.text, read.html, read.quote, read.quote_html);
        mail.shape = SHAPE;
        changed = gm
            .store
            .reread(chat, &mail.id, &mail.text, &serde_json::to_vec(&mail)?)?;
    }
    if !mail.from.is(&gm.address()) {
        people::note(gm, &mail, false)?;
    }
    Ok(changed)
}
