use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, duplex};

use super::Gm;
use super::gm::Kept;
use super::imap::Folders;
use crate::lock::lock;
use crate::store::Store;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Place {
    #[default]
    Inbox,
    Archive,
    Drafts,
}

#[derive(Clone, Copy, Default)]
pub(super) struct StoodInMail {
    pub(super) uid: u32,
    pub(super) thread: u64,
    pub(super) place: Place,
    pub(super) seen: bool,
    pub(super) refused: bool,
    pub(super) modseq: u64,
}

pub(super) fn mail(thread: u64, uid: u32) -> StoodInMail {
    StoodInMail {
        uid,
        thread,
        ..StoodInMail::default()
    }
}

pub(super) fn refused(thread: u64, uid: u32) -> StoodInMail {
    StoodInMail {
        refused: true,
        ..mail(thread, uid)
    }
}

pub(super) fn kept(gm: &Gm, thread: u64) -> Vec<String> {
    let mails = gm.store.messages(&thread.to_string(), 0, u32::MAX).unwrap();
    let mut texts: Vec<String> = mails.into_iter().map(|mail| mail.text).collect();
    texts.sort();
    texts
}

#[derive(Default)]
pub(super) struct Mailbox {
    pub(super) mails: Vec<StoodInMail>,
    pub(super) refused_when_asked: Option<&'static str>,
    pub(super) asked: Vec<String>,
    pub(super) refusals: usize,
}

impl Mailbox {
    pub(super) fn arrives(&mut self, mail: StoodInMail) {
        let modseq = self.newest_change() + 1;
        self.mails.push(StoodInMail { modseq, ..mail });
    }

    pub(super) fn change(&mut self, thread: u64, change: impl Fn(&mut StoodInMail)) {
        let modseq = self.newest_change() + 1;
        for mail in self.mails.iter_mut().filter(|mail| mail.thread == thread) {
            change(mail);
            mail.modseq = modseq;
        }
    }

    fn newest_change(&self) -> u64 {
        self.mails.iter().map(|mail| mail.modseq).max().unwrap_or(0)
    }

    fn answer(&mut self, command: &str) -> Option<String> {
        self.asked.push(command.to_string());
        let refused = self
            .refused_when_asked
            .is_some_and(|asked| command.contains(asked));
        let answer = if refused {
            None
        } else if let Some(criteria) = command.strip_prefix("UID SEARCH ") {
            Some(self.search(criteria))
        } else if let Some(rest) = command.strip_prefix("UID FETCH ") {
            self.fetch(rest)
        } else if let Some(rest) = command.strip_prefix("UID STORE ") {
            self.store(rest);
            Some(String::new())
        } else {
            Some(String::new())
        };
        self.refusals += usize::from(answer.is_none());
        answer
    }

    fn store(&mut self, rest: &str) {
        let (uids, change) = rest.split_once(' ').unwrap();
        let modseq = self.newest_change() + 1;
        for mail in self.mails.iter_mut().filter(|mail| within(uids, mail.uid)) {
            assert_eq!(change, "+FLAGS.SILENT (\\Seen)");
            mail.seen = true;
            mail.modseq = modseq;
        }
    }

    pub(super) fn unseen(&self) -> Vec<u32> {
        let unseen = self.mails.iter().filter(|mail| !mail.seen);
        unseen.map(|mail| mail.uid).collect()
    }

    fn search(&self, criteria: &str) -> String {
        let thread = criteria.strip_prefix("X-GM-THRID ").map(|rest| {
            let (thread, _) = rest.split_once(' ').unwrap_or((rest, ""));
            thread.parse::<u64>().unwrap()
        });
        let nothing = criteria.contains("category:primary") || criteria.contains("in:sent");
        let uids: Vec<String> = self
            .mails
            .iter()
            .filter(|_| !nothing)
            .filter(|mail| thread.is_none_or(|thread| mail.thread == thread))
            .filter(|mail| !criteria.contains("in:inbox") || mail.place == Place::Inbox)
            .filter(|mail| !criteria.contains("DRAFT") || mail.place == Place::Drafts)
            .map(|mail| mail.uid.to_string())
            .collect();
        format!("* SEARCH {}\r\n", uids.join(" "))
    }

    fn fetch(&self, rest: &str) -> Option<String> {
        let (uids, items) = rest.split_once(' ').unwrap();
        let since = rest
            .split_once("CHANGEDSINCE ")
            .map_or(0, |(_, since)| since.trim_end_matches(')').parse().unwrap());
        let whole = items.contains("BODY.PEEK[]");
        let newest = self.mails.iter().map(|mail| mail.uid).max();
        let mut answer = String::new();
        for (at, mail) in self.mails.iter().enumerate() {
            let named = match uids {
                "*" => Some(mail.uid) == newest,
                _ => within(uids, mail.uid),
            };
            if !named || mail.modseq <= since {
                continue;
            }
            if whole && mail.refused {
                return None;
            }
            answer += &described(at + 1, mail, items);
        }
        Some(answer)
    }
}

fn within(uids: &str, uid: u32) -> bool {
    uids.split(',').any(|part| {
        let (from, to) = part.split_once(':').unwrap_or((part, part));
        from.parse::<u32>().unwrap() <= uid && to.parse().map_or(to == "*", |to: u32| uid <= to)
    })
}

fn described(at: usize, mail: &StoodInMail, items: &str) -> String {
    let StoodInMail {
        uid,
        thread,
        modseq,
        ..
    } = mail;
    let seen = if mail.seen { "\\Seen" } else { "" };
    let label = match mail.place {
        Place::Inbox => "\"\\\\Inbox\"",
        Place::Archive => "",
        Place::Drafts => "\"\\\\Draft\"",
    };
    let (part, body) = if items.contains("BODY.PEEK[]") {
        (
            "BODY[]",
            format!(
                "Message-ID: <{uid}@example.com>\r\nFrom: Alice <alice@example.com>\r\nTo: bob@example.com\r\nSubject: Lunch\r\nDate: Tue, 17 Nov 2026 10:00:{uid:02} +0000\r\n\r\nText {uid}\r\n"
            ),
        )
    } else {
        (
            "BODY[HEADER.FIELDS (MESSAGE-ID)]",
            format!("Message-ID: <{uid}@example.com>\r\n\r\n"),
        )
    };
    format!(
        "* {at} FETCH (UID {uid} X-GM-THRID {thread} X-GM-MSGID {uid} MODSEQ ({modseq}) FLAGS ({seen}) X-GM-LABELS ({label}) {part} {{{}}}\r\n{body})\r\n",
        body.len()
    )
}

async fn serve(stream: DuplexStream, mailbox: Arc<Mutex<Mailbox>>) {
    let mut stream = BufReader::new(stream);
    stream.write_all(b"* OK ready\r\n").await.unwrap();
    let mut line = String::new();
    while stream.read_line(&mut line).await.is_ok_and(|read| read > 0) {
        let (tag, command) = line.trim_end().split_once(' ').unwrap();
        let answer = match lock(&mailbox).answer(command) {
            Some(answer) => format!("{answer}{tag} OK done\r\n"),
            None => format!("{tag} NO try again later\r\n"),
        };
        stream.write_all(answer.as_bytes()).await.unwrap();
        line.clear();
    }
}

pub(super) async fn signed_in(mails: Vec<StoodInMail>) -> (Arc<Gm>, Arc<Mutex<Mailbox>>) {
    let mut mailbox = Mailbox::default();
    for mail in mails {
        mailbox.arrives(mail);
    }
    let modseq = mailbox.newest_change();
    let mailbox = Arc::new(Mutex::new(mailbox));
    let (ours, theirs) = duplex(4096);
    tokio::spawn(serve(theirs, Arc::clone(&mailbox)));
    let mut client = async_imap::Client::new(ours);
    client.read_response().await.unwrap();
    let session = client.login("bob@example.com", "x").await.unwrap();
    let nowhere = std::path::PathBuf::from("/nonexistent");
    let gm = Gm::new(Store::in_memory().unwrap(), nowhere.clone(), nowhere);
    *gm.work.lock().await = Some(Kept::now(session));
    *lock(&gm.labels_listed) = Some(std::time::Instant::now());
    *lock(&gm.folders) = Folders {
        all: "All Mail".into(),
        validity: 1,
        modseq,
        ..Folders::default()
    };
    (Arc::new(gm), mailbox)
}
