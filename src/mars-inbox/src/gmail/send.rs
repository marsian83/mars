//! Mail sent through Gmail's SMTP with the same app password: answers, and new mails.
//! Gmail files its own copy in Sent; an answer's is kept at once under the same Message-ID,
//! so the copy finds it there. A draft is made the same way, but kept in Drafts.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use lettre::address::Envelope;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use log::warn;

use super::imap::{self, THREADS, uid_set};
use super::mail::{GMAIL_ID, Mail, Person, SHAPE};
use super::sync::{Arrival, keep, look_at_thread};
use super::{Gm, drafts};
use crate::bus::Draft;

const SMTP: &str = "smtp.gmail.com";
/// What Gmail takes as one mail's attachments.
const MAX_BYTES: u64 = 25 * 1024 * 1024;
/// How long a new mail's sender waits for Gmail to file its copy, and how often it looks.
const FILED_WITHIN: Duration = Duration::from_secs(15);
const LOOK_EVERY: Duration = Duration::from_millis(1500);

/// The mail to answer: the one asked for, else the newest from someone else, else the newest.
pub fn answered(gm: &Gm, chat: &str, message: &str) -> Result<Mail> {
    if !message.is_empty() {
        return gm.kept(chat, message);
    }
    let kept = gm.store.messages(chat, 0, u32::MAX)?;
    let newest = kept
        .iter()
        .rev()
        .find(|shown| !shown.me)
        .or(kept.last())
        .ok_or_else(|| anyhow!("no mail to answer"))?;
    gm.kept(chat, &newest.id)
}

/// To whom an answer goes: the sender (or whom they asked answers to go to), and with
/// `everyone` also the rest it went to, never you.
pub fn recipients(answered: &Mail, me: &str, everyone: bool) -> (Vec<Person>, Vec<Person>) {
    let mine = answered.from.is(me);
    let mut to = if mine {
        answered.to.clone()
    } else if answered.reply_to.is_empty() {
        vec![answered.from.clone()]
    } else {
        answered.reply_to.clone()
    };
    let mut cc = Vec::new();
    if everyone {
        let rest = answered
            .to
            .iter()
            .chain(&answered.cc)
            .filter(|person| !person.is(me));
        for person in rest {
            if !to.iter().chain(&cc).any(|kept| kept.is(&person.address)) {
                cc.push(person.clone());
            }
        }
    }
    to.retain(|person| !person.is(me));
    (to, cc)
}

pub fn subject_of(answered: &Mail) -> String {
    if answered.subject.to_ascii_lowercase().starts_with("re:") {
        answered.subject.clone()
    } else {
        format!("Re: {}", answered.subject)
    }
}

/// The words typed, then the answered mail (its quote too) quoted below them as Gmail
/// quotes it.
fn body_of(text: &str, answered: &Mail) -> String {
    let when = chrono::DateTime::from_timestamp(answered.ts, 0)
        .map(|at| {
            at.with_timezone(&chrono::Local)
                .format("%a, %-d %b %Y at %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    let quoted: String = answered
        .whole_text()
        .lines()
        .map(|line| format!("\n> {line}"))
        .collect();
    format!(
        "{text}\n\nOn {when}, {} wrote:{quoted}\n",
        answered.from.line()
    )
}

/// An address as typed: "Alice Smith <alice@example.com>" or the address alone.
pub fn person(typed: &str) -> Result<Person> {
    let typed = typed.trim();
    let wrong = || anyhow!("“{typed}” isn't an address.");
    if let Ok(mailbox) = typed.parse::<Mailbox>() {
        return Ok(Person {
            name: mailbox.name.unwrap_or_default(),
            address: mailbox.email.to_string(),
        });
    }
    let open = typed.rfind('<').ok_or_else(wrong)?;
    let address = typed[open + 1..]
        .strip_suffix('>')
        .ok_or_else(wrong)?
        .trim();
    let email: lettre::Address = address.parse().map_err(|_| wrong())?;
    let name = typed[..open].trim();
    let name = name
        .strip_prefix('"')
        .and_then(|n| n.strip_suffix('"'))
        .unwrap_or(name);
    Ok(Person {
        name: name.replace("\\\"", "\"").replace("\\\\", "\\"),
        address: email.to_string(),
    })
}

/// Every address typed, or an error naming the first that isn't one.
pub fn people(typed: &[String]) -> Result<Vec<Person>> {
    typed
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| person(line))
        .collect()
}

fn mailbox(person: &Person) -> Result<Mailbox> {
    let name = (!person.name.is_empty()).then(|| person.name.clone());
    Ok(Mailbox::new(
        name,
        person
            .address
            .parse()
            .with_context(|| format!("{}: not an address", person.address))?,
    ))
}

/// The files to attach, read: (name, type, bytes), within what Gmail takes in one mail.
pub async fn attachments(files: &[String]) -> Result<Vec<(String, String, Vec<u8>)>> {
    let mut read = Vec::new();
    let mut total = 0;
    for path in files {
        let bytes = tokio::fs::read(path)
            .await
            .with_context(|| format!("reading {path}"))?;
        total += bytes.len() as u64;
        if total > MAX_BYTES {
            bail!(
                "too big for one mail: Gmail takes {} MB at most",
                MAX_BYTES / (1024 * 1024)
            );
        }
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
        let mime = crate::mime::mime_of(&name, &bytes).to_string();
        read.push((name, mime, bytes));
    }
    Ok(read)
}

/// A mail to send or keep as a draft.
pub struct Outgoing {
    pub from: String,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub subject: String,
    /// The mail it answers: it names that one and what it answered (In-Reply-To, References).
    pub answers: Option<Mail>,
    pub body: String,
    /// (name, type, bytes)
    pub files: Vec<(String, String, Vec<u8>)>,
}

impl Outgoing {
    /// The mail in its RFC 5322 form with a fresh Message-ID, and that id. A draft keeps
    /// its Bcc and may go to nobody yet.
    pub fn build(&self, draft: bool) -> Result<(lettre::Message, String)> {
        let from = mailbox(&Person {
            name: String::new(),
            address: self.from.clone(),
        })?;
        let mut builder = lettre::Message::builder()
            .from(from.clone())
            .subject(self.subject.clone())
            .message_id(None);
        if let Some(answered) = &self.answers {
            let references = references(answered);
            if !references.is_empty() {
                builder = builder.references(
                    references
                        .iter()
                        .map(|id| format!("<{id}>"))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            }
            if !answered.id.starts_with(GMAIL_ID) {
                builder = builder.in_reply_to(format!("<{}>", answered.id));
            }
        }
        for person in &self.to {
            builder = builder.to(mailbox(person)?);
        }
        for person in &self.cc {
            builder = builder.cc(mailbox(person)?);
        }
        for person in &self.bcc {
            builder = builder.bcc(mailbox(person)?);
        }
        if draft {
            builder = builder
                .keep_bcc()
                .envelope(Envelope::new(Some(from.email.clone()), vec![from.email])?);
        }
        let words = SinglePart::plain(self.body.clone());
        let built = if self.files.is_empty() {
            builder.singlepart(words)?
        } else {
            let mut parts = MultiPart::mixed().singlepart(words);
            for (name, mime, bytes) in &self.files {
                parts = parts.singlepart(
                    Attachment::new(name.clone()).body(bytes.clone(), ContentType::parse(mime)?),
                );
            }
            builder.multipart(parts)?
        };
        let id = built
            .headers()
            .get_raw("Message-ID")
            .unwrap_or_default()
            .trim_matches(['<', '>', ' '])
            .to_string();
        Ok((built, id))
    }

    fn attached(&self) -> Vec<(String, String, u64)> {
        self.files
            .iter()
            .map(|(name, mime, bytes)| (name.clone(), mime.clone(), bytes.len() as u64))
            .collect()
    }
}

/// What an answer to `answered` names: what it answered, and it.
fn references(answered: &Mail) -> Vec<String> {
    let mut references = answered.references.clone();
    references.push(answered.id.clone());
    references.retain(|id| !id.starts_with(GMAIL_ID));
    references
}

async fn smtp(gm: &Gm, mail: lettre::Message) -> Result<()> {
    let login = gm.login()?;
    let transport = AsyncSmtpTransport::<Tokio1Executor>::relay(SMTP)?
        .credentials(Credentials::new(
            login.address.clone(),
            login.password.clone(),
        ))
        .build();
    transport
        .send(mail)
        .await
        .map_err(|e| anyhow!("Gmail didn't take the mail: {e}"))?;
    Ok(())
}

pub async fn reply(
    gm: &Gm,
    chat: &str,
    message: &str,
    text: &str,
    everyone: bool,
    files: &[String],
) -> Result<String> {
    let me = gm.address();
    let answered = answered(gm, chat, message)?;
    let (to, cc) = recipients(&answered, &me, everyone);
    if to.is_empty() && cc.is_empty() {
        return Err(anyhow!("nobody to answer"));
    }
    let outgoing = Outgoing {
        from: me.clone(),
        to,
        cc,
        bcc: Vec::new(),
        subject: subject_of(&answered),
        body: body_of(text, &answered),
        files: attachments(files).await?,
        answers: Some(answered),
    };
    let (sent, id) = outgoing.build(false)?;
    smtp(gm, sent).await?;
    let mail = Mail {
        id: id.clone(),
        subject: outgoing.subject.clone(),
        from: Person {
            name: String::new(),
            address: me,
        },
        ts: chrono::Utc::now().timestamp(),
        text: text.to_string(),
        attachments: outgoing.attached(),
        references: outgoing
            .answers
            .as_ref()
            .map(references)
            .unwrap_or_default(),
        shape: SHAPE,
        to: outgoing.to,
        cc: outgoing.cc,
        ..Mail::default()
    };
    match keep(gm, chat, &mail, true) {
        Ok(_) => gm.announce(chat, &id).await,
        Err(e) => warn!("keeping the answer sent: {e:#}"),
    }
    gm.notes.forget(chat).await;
    if drafts::has(gm, chat)
        && let Err(e) = drafts::drop(gm, chat).await
    {
        warn!("dropping the draft of an answer sent: {e:#}");
    }
    Ok(id)
}

/// Sends a new mail, drops the draft it was written in, and brings in the thread Gmail
/// files it in (answered: "" when Gmail hadn't filed it within FILED_WITHIN).
pub async fn compose(gm: &Gm, draft: &Draft, chat: &str) -> Result<String> {
    let to = people(&draft.to)?;
    let cc = people(&draft.cc)?;
    let bcc = people(&draft.bcc)?;
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        bail!("Who is it to? Add an address.");
    }
    let outgoing = Outgoing {
        from: gm.address(),
        to,
        cc,
        bcc,
        subject: draft.subject.trim().to_string(),
        answers: None,
        body: draft.text.clone(),
        files: attachments(&draft.files).await?,
    };
    let (sent, id) = outgoing.build(false)?;
    smtp(gm, sent).await?;
    if !chat.is_empty()
        && let Err(e) = drafts::drop(gm, chat).await
    {
        warn!("dropping the draft of a mail sent: {e:#}");
    }
    let started = tokio::time::Instant::now();
    while started.elapsed() < FILED_WITHIN {
        tokio::time::sleep(LOOK_EVERY).await;
        let looked = gm
            .with_session(async |session, _| {
                imap::noop(session).await?;
                let uids =
                    imap::search(session, &format!("HEADER Message-ID {}", imap::quoted(&id)))
                        .await?;
                let Some(thread) = imap::fetch(session, &uid_set(&uids), THREADS, "")
                    .await?
                    .first()
                    .map(|row| row.thread)
                else {
                    return Ok(None);
                };
                look_at_thread(gm, session, thread, Arrival::Live).await?;
                Ok(Some(thread.to_string()))
            })
            .await;
        let filed = match looked {
            Ok(filed) => filed,
            Err(e) => {
                warn!("looking for the mail sent: {e:#}");
                return Ok(String::new());
            }
        };
        if let Some(thread) = filed {
            if let Some(bus) = gm.bus.get() {
                bus.history("").await;
            }
            return Ok(thread);
        }
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::{Mail, Outgoing, Person, body_of, people, person, recipients, subject_of};

    fn someone(name: &str, address: &str) -> Person {
        Person {
            name: name.into(),
            address: address.into(),
        }
    }

    fn asked() -> Mail {
        Mail {
            id: "a1@example.com".into(),
            subject: "Lunch".into(),
            from: someone("Alice", "alice@example.com"),
            to: vec![
                someone("You", "you@example.com"),
                someone("Frank", "frank@example.com"),
            ],
            cc: vec![
                someone("", "olivia@example.com"),
                someone("", "alice@example.com"),
            ],
            text: "Friday?\nOr Monday.".into(),
            references: vec!["z9@example.com".into()],
            ..Mail::default()
        }
    }

    #[test]
    fn an_answer_goes_to_the_sender_or_to_everyone_but_you() {
        let (to, cc) = recipients(&asked(), "YOU@example.com", false);
        assert_eq!(
            (to, cc),
            (vec![someone("Alice", "alice@example.com")], vec![])
        );
        let (to, cc) = recipients(&asked(), "you@example.com", true);
        assert_eq!(to, [someone("Alice", "alice@example.com")]);
        assert_eq!(
            cc,
            [
                someone("Frank", "frank@example.com"),
                someone("", "olivia@example.com")
            ]
        );
    }

    #[test]
    fn an_answer_honours_reply_to_and_your_own_mail_goes_where_it_went() {
        let mut list = asked();
        list.reply_to = vec![someone("", "list@example.com")];
        assert_eq!(
            recipients(&list, "you@example.com", false).0,
            [someone("", "list@example.com")]
        );
        let mut yours = asked();
        yours.from = someone("", "you@example.com");
        assert_eq!(
            recipients(&yours, "you@example.com", false).0,
            [someone("Frank", "frank@example.com")]
        );
    }

    #[test]
    fn the_answer_quotes_what_it_answers_its_quote_too() {
        assert_eq!(subject_of(&asked()), "Re: Lunch");
        let body = body_of("Friday.", &asked());
        assert!(body.starts_with("Friday.\n\nOn "));
        assert!(body.ends_with(" Alice <alice@example.com> wrote:\n> Friday?\n> Or Monday.\n"));
        let mut cut = asked();
        cut.quote = "On Mon, Frank wrote:\n> Lunch?".into();
        assert!(
            body_of("Yes.", &cut)
                .ends_with("> Or Monday.\n> \n> On Mon, Frank wrote:\n> > Lunch?\n")
        );
    }

    #[test]
    fn an_address_is_taken_as_typed_or_named_as_not_one() {
        assert_eq!(
            person(" Alice Smith <alice@example.com> ").unwrap(),
            someone("Alice Smith", "alice@example.com")
        );
        assert_eq!(
            person("frank@example.com").unwrap(),
            someone("", "frank@example.com")
        );
        assert_eq!(
            person("alice@").unwrap_err().to_string(),
            "“alice@” isn't an address."
        );
        let typed = [
            "olivia@example.com".to_string(),
            " ".to_string(),
            "nope".to_string(),
        ];
        assert_eq!(
            people(&typed).unwrap_err().to_string(),
            "“nope” isn't an address."
        );
    }

    #[test]
    fn a_draft_keeps_its_bcc_and_names_what_it_answers() {
        let draft = Outgoing {
            from: "you@example.com".into(),
            to: vec![someone("Alice", "alice@example.com")],
            cc: Vec::new(),
            bcc: vec![someone("", "boss@example.com")],
            subject: "Re: Lunch".into(),
            answers: Some(asked()),
            body: "Friday.".into(),
            files: vec![("menu.txt".into(), "text/plain".into(), b"soup".to_vec())],
        };
        let (built, id) = draft.build(true).unwrap();
        let raw = String::from_utf8(built.formatted()).unwrap();
        assert!(raw.contains("Bcc: boss@example.com\r\n"));
        assert!(raw.contains("In-Reply-To: <a1@example.com>\r\n"));
        assert!(raw.contains("References: <z9@example.com> <a1@example.com>\r\n"));
        assert!(raw.contains(&format!("Message-ID: <{id}>\r\n")));
        assert!(raw.contains("filename=\"menu.txt\""));
        let sent = Outgoing {
            bcc: Vec::new(),
            answers: None,
            files: Vec::new(),
            ..draft
        };
        let (built, _) = sent.build(false).unwrap();
        let raw = String::from_utf8(built.formatted()).unwrap();
        assert!(!raw.contains("In-Reply-To") && !raw.contains("References"));
        let nobody = Outgoing {
            to: Vec::new(),
            ..sent
        };
        assert!(nobody.build(true).is_ok());
    }
}
