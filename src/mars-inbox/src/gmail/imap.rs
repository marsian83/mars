//! Gmail over IMAP: a signed-in connection to All Mail, and the commands the daemon uses.
//!
//! Gmail's own extensions do the work: X-GM-THRID (the thread a mail is in), X-GM-LABELS
//! (\Inbox while it's in the inbox), X-GM-RAW (a search written as in Gmail's search box,
//! "category:primary"). async-imap parses X-GM-THRID but has no accessor for it, so a fetch
//! here reads the responses itself.

use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_imap::error::Error as ImapError;
use async_imap::imap_proto::{AttributeValue, Response, Status};
use async_imap::types::NameAttribute;
use futures_util::TryStreamExt;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

pub type Session = async_imap::Session<TlsStream<TcpStream>>;

const HOST: &str = "imap.gmail.com";
const PORT: u16 = 993;
/// The longest one exchange with Gmail may take (a command, or one answer of a fetch): past
/// it the connection is taken for dead (a laptop woken from sleep keeps a socket nothing
/// answers on). A whole job may take far longer: the first look is hundreds of exchanges.
pub const LONGEST: Duration = Duration::from_secs(60);
/// What a fetch asks of every mail it looks at: enough to place it, not its body.
pub const OUTLINE: &str =
    "UID X-GM-THRID X-GM-MSGID FLAGS X-GM-LABELS BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]";
/// The same, and the whole mail.
pub const WHOLE: &str = "UID X-GM-THRID X-GM-MSGID FLAGS X-GM-LABELS BODY.PEEK[]";
/// Which threads a change touched (each row comes with its MODSEQ).
pub const THREADS: &str = "UID X-GM-THRID";
/// Which threads a change touched, and whether the mail is a draft.
pub const CHANGES: &str = "UID X-GM-THRID FLAGS X-GM-LABELS";
/// How much of a mail a search brings in at first: its text, mostly; whole once its thread
/// is opened.
pub const PARTIAL: usize = 64 * 1024;
/// A mail as a search brings it in.
pub static SHALLOW: LazyLock<String> = LazyLock::new(|| {
    format!("UID X-GM-THRID X-GM-MSGID FLAGS X-GM-LABELS BODY.PEEK[]<0.{PARTIAL}>")
});
/// The drafts, wherever Gmail keeps them (\Draft is a flag in Drafts, a label in All Mail).
pub const DRAFTS: &str = "OR DRAFT X-GM-LABELS \"\\\\Draft\"";

static TLS: LazyLock<TlsConnector> = LazyLock::new(|| {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    TlsConnector::from(Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ))
});

/// Google said no to the address and password (not the network, not a busy server): what
/// to tell the person, who must change something before trying again.
#[derive(Debug)]
pub struct Refused(pub &'static str);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Refused {}

/// Which of Gmail's NOs to LOGIN mean the login itself is wrong. The rest ("Temporary System
/// Error", too many connections, "log in via your web browser") pass, and are tried again.
fn refusal(said: &str) -> Option<Refused> {
    if said.contains("not enabled for IMAP") {
        Some(Refused(
            "IMAP is off for this account: turn it on in Gmail's settings, under Forwarding and POP/IMAP.",
        ))
    } else if said.contains("Application-specific password required") {
        Some(Refused(
            "Google wants an app password here, not the account's own password.",
        ))
    } else if said.contains("[AUTHENTICATIONFAILED]") {
        Some(Refused(
            "Google didn't accept that address and app password.",
        ))
    } else {
        None
    }
}

/// The longest a NOOP may take on a connection that should be idle and well.
const NOOP_WITHIN: Duration = Duration::from_secs(10);

/// Whether the connection still answers: one that sat quiet may have been dropped on the way
/// without a word, and would only show it after LONGEST.
pub async fn answers(session: &mut Session) -> bool {
    tokio::time::timeout(NOOP_WITHIN, session.noop())
        .await
        .is_ok_and(|done| done.is_ok())
}

/// `exchange`, given up on after LONGEST.
pub async fn bounded<T>(exchange: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(LONGEST, exchange)
        .await
        .map_err(|_| ImapError::ConnectionLost)?
}

/// The connection can't be used any more (as opposed to Gmail saying no to one command).
pub fn broken(e: &anyhow::Error) -> bool {
    e.chain().any(|cause| {
        cause.is::<std::io::Error>()
            || matches!(
                cause.downcast_ref::<ImapError>(),
                Some(ImapError::Io(_) | ImapError::ConnectionLost | ImapError::Parse(_))
            )
    })
}

/// Opens All Mail again after another folder was open: everything here works on it. A
/// connection that can't is taken for broken (the next job opens a fresh one).
pub async fn back_to_all(session: &mut Session, folders: &Folders) -> Result<()> {
    let opened = bounded(async { Ok(session.select_condstore(&folders.all).await?) }).await;
    opened.map(|_| ()).map_err(|e| {
        anyhow!(ImapError::ConnectionLost).context(format!("opening All Mail again: {e:#}"))
    })
}

/// Runs `job` with `folder` open instead of All Mail, and opens All Mail again after it,
/// whatever the job's outcome.
pub async fn in_folder<T>(
    session: &mut Session,
    folders: &Folders,
    folder: &str,
    job: impl AsyncFnOnce(&mut Session) -> Result<T>,
) -> Result<T> {
    let opened = bounded(async { Ok(session.select(folder).await?) }).await;
    let done = match opened {
        Ok(_) => job(session).await,
        Err(e) => Err(e),
    };
    back_to_all(session, folders).await?;
    done
}

/// Signs in and opens All Mail (with CONDSTORE, so changes can be asked for since a point).
pub async fn connect(address: &str, password: &str) -> Result<(Session, Folders)> {
    bounded(async {
        let tcp = TcpStream::connect((HOST, PORT))
            .await
            .context("reaching Gmail")?;
        tcp.set_nodelay(true)?;
        let tls = TLS
            .connect(ServerName::try_from(HOST)?, tcp)
            .await
            .context("Gmail's certificate")?;
        let mut client = async_imap::Client::new(tls);
        client
            .read_response()
            .await?
            .ok_or(ImapError::ConnectionLost)?;
        let mut session = match client.login(address, password).await {
            Ok(session) => session,
            Err((ImapError::No(said), _)) => match refusal(&said) {
                Some(refused) => return Err(refused.into()),
                None => bail!("Gmail can't sign in now: {said}"),
            },
            Err((e, _)) => return Err(e.into()),
        };
        let folders = Folders::find(&mut session).await?;
        let opened = session.select_condstore(&folders.all).await?;
        let folders = Folders {
            validity: opened.uid_validity.unwrap_or(0),
            modseq: opened.highest_modseq.unwrap_or(0),
            ..folders
        };
        Ok((session, folders))
    })
    .await
}

/// The folders Gmail names in the account's language, found by what they are for, the
/// account's own labels, and where All Mail stood when it was opened.
#[derive(Clone, Default)]
pub struct Folders {
    pub all: String,
    pub trash: String,
    pub drafts: String,
    /// The account's own labels as read (not as IMAP spells them), "Work/Clients" for a
    /// nested one, sorted.
    pub labels: Vec<String>,
    pub validity: u32,
    pub modseq: u64,
}

impl Folders {
    pub async fn find(session: &mut Session) -> Result<Self> {
        let names: Vec<_> =
            bounded(async { Ok(session.list(None, Some("*")).await?.try_collect().await?) })
                .await?;
        let named = |what: NameAttribute<'static>| {
            names
                .iter()
                .find(|name| name.attributes().contains(&what))
                .map(|name| name.name().to_string())
        };
        let all = named(NameAttribute::All)
            .ok_or_else(|| anyhow!("this account has no All Mail folder"))?;
        let system = all
            .rsplit_once('/')
            .map_or(String::new(), |(parent, _)| format!("{parent}/"));
        let mut labels: Vec<String> = names
            .iter()
            .filter(|name| {
                let own = name.attributes().iter().all(|attribute| matches!(attribute, NameAttribute::Extension(e) if e.contains("Children")));
                own && name.name() != "INBOX" && (system.is_empty() || !name.name().starts_with(&system))
            })
            .map(|name| from_utf7(name.name()))
            .collect();
        labels.sort_by_key(|label| label.to_lowercase());
        Ok(Self {
            all,
            trash: named(NameAttribute::Trash).unwrap_or_default(),
            drafts: named(NameAttribute::Drafts).unwrap_or_default(),
            labels,
            ..Self::default()
        })
    }
}

/// One mail as a fetch saw it.
#[derive(Debug, Default, Clone)]
pub struct Row {
    pub uid: u32,
    pub thread: u64,
    /// Gmail's own id for the mail, the same in every folder.
    pub gmail_id: u64,
    pub modseq: u64,
    pub seen: bool,
    pub flagged: bool,
    pub draft: bool,
    /// Its labels, the account's own as read (not as IMAP spells them).
    pub labels: Vec<String>,
    /// The header or the whole mail, as asked.
    pub data: Vec<u8>,
}

impl Row {
    pub fn in_inbox(&self) -> bool {
        self.labels.iter().any(|label| label == "\\Inbox")
    }

    fn of(attributes: &[AttributeValue]) -> Self {
        let mut row = Row::default();
        for attribute in attributes {
            match attribute {
                AttributeValue::Uid(uid) => row.uid = *uid,
                AttributeValue::GmailThrId(thread) => row.thread = *thread,
                AttributeValue::GmailMsgId(id) => row.gmail_id = *id,
                AttributeValue::ModSeq(modseq) => row.modseq = *modseq,
                AttributeValue::Flags(flags) => {
                    row.seen = flags.iter().any(|flag| flag == "\\Seen");
                    row.flagged = flags.iter().any(|flag| flag == "\\Flagged");
                    row.draft |= flags.iter().any(|flag| flag == "\\Draft");
                }
                AttributeValue::GmailLabels(labels) => {
                    row.labels = labels
                        .iter()
                        .map(|label| from_utf7(&unquoted(label)))
                        .collect();
                    row.draft |= row.labels.iter().any(|label| label == "\\Draft");
                }
                AttributeValue::BodySection {
                    data: Some(data), ..
                } => row.data = data.to_vec(),
                _ => {}
            }
        }
        row
    }
}

/// A label as Gmail meant it: it sends system labels quoted ("\\Inbox"), and the parser
/// leaves a quoted string's escapes in.
fn unquoted(label: &str) -> String {
    label.replace("\\\\", "\\").replace("\\\"", "\"")
}

/// `items` (OUTLINE, WHOLE, THREADS) of the mails `uids` names ("4,9,12", "1:*"), and
/// `modifier` after them ("(CHANGEDSINCE 812)", or nothing).
pub async fn fetch(
    session: &mut Session,
    uids: &str,
    items: &str,
    modifier: &str,
) -> Result<Vec<Row>> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let command = match modifier {
        "" => format!("UID FETCH {uids} ({items})"),
        _ => format!("UID FETCH {uids} ({items}) {modifier}"),
    };
    let asked = bounded(async { Ok(session.run_command(command).await?) }).await?;
    let mut rows = Vec::new();
    loop {
        let response = bounded(async { Ok(session.read_response().await?) })
            .await?
            .ok_or(ImapError::ConnectionLost)?;
        match response.parsed() {
            Response::Fetch(_, attributes) => {
                let row = Row::of(attributes);
                // (Gmail also tells of changes made elsewhere unasked, as a FETCH without
                // the thread every fetch here asks for)
                if row.thread != 0 {
                    rows.push(row);
                }
            }
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == asked => {
                if *status != Status::Ok {
                    bail!(
                        "fetching: {}",
                        outcome.information.as_deref().unwrap_or("refused")
                    );
                }
                return Ok(rows);
            }
            _ => {}
        }
    }
}

/// Text as one IMAP quoted string.
pub fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A search as typed in Gmail's search box, as an IMAP argument.
pub fn gmail_search(query: &str) -> String {
    format!("X-GM-RAW {}", quoted(&query.replace(['\r', '\n'], " ")))
}

/// The mails `criteria` finds (IMAP SEARCH criteria), the oldest first.
pub async fn search(session: &mut Session, criteria: &str) -> Result<Vec<u32>> {
    let found: HashSet<u32> = bounded(async { Ok(session.uid_search(criteria).await?) }).await?;
    let mut uids: Vec<u32> = found.into_iter().collect();
    uids.sort_unstable();
    Ok(uids)
}

/// UIDs as IMAP takes a set of them, a run of consecutive ones as a range ("4,9:12").
pub fn uid_set(uids: &[u32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut at = 0;
    while at < uids.len() {
        let mut end = at;
        while end + 1 < uids.len() && uids[end + 1] == uids[end].wrapping_add(1) {
            end += 1;
        }
        parts.push(if end > at {
            format!("{}:{}", uids[at], uids[end])
        } else {
            uids[at].to_string()
        });
        at = end + 1;
    }
    parts.join(",")
}

/// IMAP criteria for any of these mails, by Gmail's ids.
pub fn any_of(gmail_ids: &[u64]) -> String {
    let ors = "OR ".repeat(gmail_ids.len().saturating_sub(1));
    let each: Vec<String> = gmail_ids
        .iter()
        .map(|id| format!("X-GM-MSGID {id}"))
        .collect();
    format!("{ors}{}", each.join(" "))
}

/// Has the server tell what changed in the open folder (a mail just added to it).
pub async fn noop(session: &mut Session) -> Result<()> {
    bounded(async { Ok(session.noop().await?) }).await
}

/// Adds (`+`) or takes away (`-`) flags or labels: `change` "+FLAGS.SILENT (\Seen)",
/// "-X-GM-LABELS (\Inbox)".
pub async fn store(session: &mut Session, uids: &[u32], change: &str) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    bounded(async {
        let _: Vec<_> = session
            .uid_store(uid_set(uids), change)
            .await?
            .try_collect()
            .await?;
        Ok(())
    })
    .await
}

/// The mails of a label, as IMAP searches them.
pub fn labelled(label: &str) -> String {
    format!("X-GM-LABELS {}", quoted(&to_utf7(label)))
}

/// Adds a mail to `folder` (`flags` "(\Draft \Seen)").
pub async fn append(session: &mut Session, folder: &str, flags: &str, mail: &[u8]) -> Result<()> {
    bounded(async { Ok(session.append(folder, Some(flags), None, mail).await?) }).await
}

/// Removes mails of the open folder for good (only these: UIDPLUS's UID EXPUNGE).
pub async fn expunge(session: &mut Session, uids: &[u32]) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    store(session, uids, "+FLAGS.SILENT (\\Deleted)").await?;
    bounded(async {
        let _: Vec<_> = session
            .uid_expunge(uid_set(uids))
            .await?
            .try_collect()
            .await?;
        Ok(())
    })
    .await
}

pub async fn move_to(session: &mut Session, uids: &[u32], folder: &str) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    bounded(async { Ok(session.uid_mv(uid_set(uids), folder).await?) }).await
}

/// A folder's name as IMAP spells it (modified UTF-7, RFC 3501 5.1.3), as read.
pub fn from_utf7(name: &str) -> String {
    let mut read = String::new();
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        read.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            read.push_str(&rest[start..]);
            return read;
        };
        let encoded = &after[..end];
        if encoded.is_empty() {
            read.push('&');
        } else {
            let bytes = from_base64(encoded);
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            read.push_str(&String::from_utf16_lossy(&units));
        }
        rest = &after[end + 1..];
    }
    read.push_str(rest);
    read
}

/// A folder's name as IMAP spells it (modified UTF-7).
pub fn to_utf7(name: &str) -> String {
    let mut spelled = String::new();
    let mut pending: Vec<u16> = Vec::new();
    let flush = |pending: &mut Vec<u16>, spelled: &mut String| {
        if !pending.is_empty() {
            let bytes: Vec<u8> = pending.iter().flat_map(|unit| unit.to_be_bytes()).collect();
            spelled.push('&');
            spelled.push_str(&to_base64(&bytes));
            spelled.push('-');
            pending.clear();
        }
    };
    for c in name.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut pending, &mut spelled);
            match c {
                '&' => spelled.push_str("&-"),
                _ => spelled.push(c),
            }
        } else {
            pending.extend(c.encode_utf16(&mut [0; 2]).iter());
        }
    }
    flush(&mut pending, &mut spelled);
    spelled
}

/// Modified UTF-7's base64: "," for "/", no padding.
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+,";

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, byte)| n | u32::from(*byte) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(BASE64[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn from_base64(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes() {
        let Some(value) = BASE64.iter().position(|b| *b == c) else {
            continue;
        };
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::{
        Refused, any_of, from_utf7, gmail_search, labelled, refusal, to_utf7, uid_set, unquoted,
    };

    #[test]
    fn a_label_reads_as_its_name_and_goes_back_as_imap_spells_it() {
        assert_eq!(from_utf7("Caf&AOk-"), "Café");
        assert_eq!(from_utf7("Work/Clients &- Co"), "Work/Clients & Co");
        assert_eq!(from_utf7("&ZeVnLIqe-"), "日本語");
        assert_eq!(to_utf7("Café"), "Caf&AOk-");
        assert_eq!(to_utf7("日本語"), "&ZeVnLIqe-");
        assert_eq!(to_utf7("A & B"), "A &- B");
        assert_eq!(to_utf7("Notes"), "Notes");
        assert_eq!(from_utf7(&to_utf7("Reisen 🌍 2026")), "Reisen 🌍 2026");
        assert_eq!(labelled("Work/Café"), "X-GM-LABELS \"Work/Caf&AOk-\"");
    }

    #[test]
    fn a_search_is_quoted_as_one_argument() {
        assert_eq!(
            gmail_search(r#"from:"Alice" in:inbox"#),
            r#"X-GM-RAW "from:\"Alice\" in:inbox""#
        );
    }

    #[test]
    fn uids_go_as_a_list_runs_as_ranges() {
        assert_eq!(uid_set(&[4, 9, 12]), "4,9,12");
        assert_eq!(uid_set(&[4, 9, 10, 11, 12, 20, 21]), "4,9:12,20:21");
        assert_eq!(uid_set(&[]), "");
    }

    #[test]
    fn mails_are_searched_together() {
        assert_eq!(any_of(&[7]), "X-GM-MSGID 7");
        assert_eq!(
            any_of(&[7, 8, 9]),
            "OR OR X-GM-MSGID 7 X-GM-MSGID 8 X-GM-MSGID 9"
        );
    }

    #[test]
    fn a_quoted_system_label_reads_as_gmail_means_it() {
        assert_eq!(unquoted(r"\\Inbox"), r"\Inbox");
        assert_eq!(unquoted(r#"Muy \"Importante\""#), r#"Muy "Importante""#);
    }

    #[test]
    fn only_a_wrong_login_is_refused_and_says_what_to_change() {
        let Some(Refused(said)) = refusal("[ALERT] Your account is not enabled for IMAP use.")
        else {
            panic!()
        };
        assert!(said.starts_with("IMAP is off"));
        let Some(Refused(said)) =
            refusal("[ALERT] Application-specific password required: https://support.google.com/")
        else {
            panic!()
        };
        assert!(said.contains("app password"));
        let Some(Refused(said)) = refusal("[AUTHENTICATIONFAILED] Invalid credentials (Failure)")
        else {
            panic!()
        };
        assert!(said.starts_with("Google didn't accept"));
        assert!(refusal("[UNAVAILABLE] Temporary System Error").is_none());
        assert!(refusal("[ALERT] Too many simultaneous connections. (Failure)").is_none());
    }
}
