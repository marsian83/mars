//! Whom a new mail may go to: everyone kept mail came from or went to, and everyone the
//! account wrote to (the headers of its newest sent mail, read once a day), the ones written
//! to most first. Asked for as an address is typed, so answered from the store alone.

use std::collections::HashMap;

use anyhow::Result;
use mail_parser::MessageParser;

use super::Gm;
use super::imap::{self, uid_set};
use super::mail::{self, Mail, Person};

/// When the sent mail was last read (s), and how often it's read again.
const HARVESTED: &str = "people";
const HARVEST_EVERY: i64 = 24 * 60 * 60;
/// The newest sent mails read.
const SENT_MAILS: usize = 2000;
const HEADERS: &str = "UID X-GM-THRID BODY.PEEK[HEADER.FIELDS (TO CC BCC DATE)]";

/// An address that sends and takes no answers: not someone to write to.
fn automated(address: &str) -> bool {
    let local = address
        .split('@')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "noreply",
        "no-reply",
        "no_reply",
        "donotreply",
        "do-not-reply",
        "mailer-daemon",
        "bounce",
        "notification",
    ]
    .iter()
    .any(|word| local.contains(word))
}

/// The people of a mail just kept: whom it went to, if it's yours; else who sent it and
/// who else had it.
pub fn note(gm: &Gm, mail: &Mail, mine: bool) -> Result<()> {
    let me = gm.address();
    let everyone: Vec<&Person> = if mine {
        mail.to.iter().chain(&mail.cc).chain(&mail.bcc).collect()
    } else {
        std::iter::once(&mail.from)
            .chain(&mail.to)
            .chain(&mail.cc)
            .collect()
    };
    for person in everyone {
        if !person.is(&me) && !person.address.is_empty() && !automated(&person.address) {
            gm.store
                .note_address(&person.address, &person.name, mine, mail.ts)?;
        }
    }
    Ok(())
}

/// (name, address) whose name or address holds `query`; never you.
pub fn find(gm: &Gm, query: &str, limit: u32) -> Result<Vec<(String, String)>> {
    gm.store.addresses(query, limit.clamp(1, 50), &gm.address())
}

/// Reads whom the newest sent mails went to, once a day.
pub async fn harvest_if_due(gm: &Gm) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let last = gm
        .store
        .meta(HARVESTED)
        .and_then(|at| at.parse::<i64>().ok());
    if last.is_some_and(|at| now - at < HARVEST_EVERY) {
        return Ok(());
    }
    let rows = gm
        .with_session(async |session, _| {
            let sent = imap::search(session, &imap::gmail_search("in:sent")).await?;
            let newest = &sent[sent.len().saturating_sub(SENT_MAILS)..];
            imap::fetch(session, &uid_set(newest), HEADERS, "").await
        })
        .await?;
    gm.store.set_written(&tally(
        rows.iter().map(|row| row.data.as_slice()),
        &gm.address(),
    ))?;
    gm.store.set_meta(HARVESTED, &now.to_string())
}

/// How many of these mails (their headers) went to each address, but `me`, and the newest:
/// (address, name, mails, newest).
fn tally<'a>(headers: impl Iterator<Item = &'a [u8]>, me: &str) -> Vec<(String, String, u32, i64)> {
    let mut counted: HashMap<String, (String, u32, i64)> = HashMap::new();
    for header in headers {
        let Some(parsed) = MessageParser::default().parse_headers(header) else {
            continue;
        };
        let ts = parsed.date().map_or(0, mail_parser::DateTime::to_timestamp);
        let mut everyone = mail::people(parsed.to());
        everyone.extend(mail::people(parsed.cc()));
        everyone.extend(mail::people(parsed.bcc()));
        everyone.sort_by_key(|person| person.address.to_lowercase());
        everyone.dedup_by_key(|person| person.address.to_lowercase());
        for person in everyone
            .into_iter()
            .filter(|person| !person.is(me) && !person.address.is_empty())
        {
            let entry = counted.entry(person.address.to_lowercase()).or_default();
            if !person.name.is_empty() && ts >= entry.2 {
                entry.0 = person.name;
            }
            entry.1 += 1;
            entry.2 = entry.2.max(ts);
        }
    }
    counted
        .into_iter()
        .map(|(address, (name, count, last))| (address, name, count, last))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{automated, tally};
    use crate::store::Store;

    #[test]
    fn sent_mail_counts_each_person_once_per_mail() {
        let first = b"To: Alice Smith <Alice@example.com>, you@example.com\r\nCc: alice@example.com\r\nDate: Tue, 17 Nov 2026 10:00:00 +0000\r\n\r\n";
        let second = b"To: alice@example.com\r\nBcc: Frank <frank@example.com>\r\nDate: Wed, 18 Nov 2026 10:00:00 +0000\r\n\r\n";
        let mut counted = tally([&first[..], &second[..]].into_iter(), "YOU@example.com");
        counted.sort();
        assert_eq!(
            counted,
            [
                (
                    "alice@example.com".to_string(),
                    "Alice Smith".to_string(),
                    2,
                    1_794_996_000
                ),
                (
                    "frank@example.com".to_string(),
                    "Frank".to_string(),
                    1,
                    1_794_996_000
                ),
            ]
        );
    }

    #[test]
    fn the_ones_written_to_most_come_first_then_the_latest() {
        let store = Store::in_memory().unwrap();
        store
            .note_address("Olivia@example.com", "Olivia", false, 300)
            .unwrap();
        store
            .note_address("alice@example.com", "Alice", true, 100)
            .unwrap();
        store
            .note_address("bob@example.com", "", false, 200)
            .unwrap();
        store
            .note_address("you@example.com", "You", true, 400)
            .unwrap();
        let found = store.addresses("", 10, "YOU@example.com").unwrap();
        let addresses: Vec<&str> = found.iter().map(|(_, address)| address.as_str()).collect();
        assert_eq!(
            addresses,
            ["alice@example.com", "olivia@example.com", "bob@example.com"]
        );
        assert_eq!(
            store.addresses("OLI", 10, "").unwrap(),
            [("Olivia".to_string(), "olivia@example.com".to_string())]
        );
        store
            .set_written(&[("bob@example.com".into(), "Bob".into(), 5, 50)])
            .unwrap();
        let found = store.addresses("a", 10, "you@example.com").unwrap();
        assert_eq!(found[0], ("Bob".to_string(), "bob@example.com".to_string()));
        assert_eq!(found[1].1, "olivia@example.com");
        assert_eq!(store.addresses("100%", 10, "").unwrap(), []);
    }

    #[test]
    fn automated_senders_are_no_one_to_write_to() {
        assert!(automated("no-reply@accounts.google.com"));
        assert!(automated("NoReply@example.com"));
        assert!(!automated("alice@noreply-free.example.com"));
    }
}
