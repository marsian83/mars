use std::collections::HashSet;
use std::fmt::Debug;

use anyhow::Result;
use async_imap::error::Error as ImapError;
use async_imap::imap_proto::{MailboxDatum, Response, Status};
use tokio::io::{AsyncRead, AsyncWrite};

use super::refused::Declined;
use super::session::bounded;
use super::utf7::to_utf7;

pub(crate) const DRAFTS: &str = "OR DRAFT X-GM-LABELS \"\\\\Draft\"";

pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub(crate) fn gmail_search(query: &str) -> String {
    format!("X-GM-RAW {}", quoted(&query.replace(['\r', '\n'], " ")))
}

pub(crate) async fn search<S>(
    session: &mut async_imap::Session<S>,
    criteria: &str,
) -> Result<Vec<u32>>
where
    S: AsyncRead + AsyncWrite + Unpin + Debug + Send,
{
    let command = format!("UID SEARCH {criteria}");
    let asked = bounded(async { Ok(session.run_command(command).await?) }).await?;
    let mut found = HashSet::new();
    loop {
        let response = bounded(async { Ok(session.read_response().await?) })
            .await?
            .ok_or(ImapError::ConnectionLost)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(uids)) => found.extend(uids),
            Response::Done {
                tag,
                status,
                outcome,
            } if *tag == asked => {
                if *status != Status::Ok {
                    let said = outcome.information.as_deref().unwrap_or("refused");
                    return Err(Declined(format!("searching: {said}")).into());
                }
                let mut uids: Vec<u32> = found.into_iter().collect();
                uids.sort_unstable();
                return Ok(uids);
            }
            _ => {}
        }
    }
}

pub(crate) fn uid_set(uids: &[u32]) -> String {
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

pub(crate) fn any_of(gmail_ids: &[u64]) -> String {
    let ors = "OR ".repeat(gmail_ids.len().saturating_sub(1));
    let each: Vec<String> = gmail_ids
        .iter()
        .map(|id| format!("X-GM-MSGID {id}"))
        .collect();
    format!("{ors}{}", each.join(" "))
}

pub(crate) fn labelled(label: &str) -> String {
    format!("X-GM-LABELS {}", quoted(&to_utf7(label)))
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, duplex};

    use super::{Declined, any_of, gmail_search, labelled, search, uid_set};

    async fn answering(
        untagged: &'static str,
        done: Option<&'static str>,
    ) -> anyhow::Result<Vec<u32>> {
        let (ours, theirs) = duplex(4096);
        let server = tokio::spawn(serve(theirs, untagged, done));
        let mut client = async_imap::Client::new(ours);
        client.read_response().await?;
        let mut session = client.login("alice", "x").await.map_err(|(e, _)| e)?;
        let found = search(&mut session, "ALL").await;
        server.await?;
        found
    }

    async fn serve(stream: DuplexStream, untagged: &str, done: Option<&str>) {
        let mut stream = BufReader::new(stream);
        stream.write_all(b"* OK ready\r\n").await.unwrap();
        for (untagged, done) in [("", Some("OK")), (untagged, done)] {
            let mut line = String::new();
            stream.read_line(&mut line).await.unwrap();
            let tag = line.split(' ').next().unwrap();
            let mut answer = untagged.to_string();
            if let Some(done) = done {
                answer = format!("{answer}{tag} {done} said\r\n");
            }
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    }

    #[tokio::test]
    async fn an_answered_search_gives_its_uids_in_order() {
        let found = answering("* SEARCH 9 4\r\n", Some("OK")).await;
        assert_eq!(found.unwrap(), [4, 9]);
    }

    #[tokio::test]
    async fn a_search_cut_off_or_refused_is_not_one_that_found_nothing() {
        for (untagged, done, declined) in [
            ("", None, false),
            ("* SEARCH 4\r\n", None, false),
            ("", Some("NO"), true),
            ("", Some("BAD"), true),
        ] {
            let failed = answering(untagged, done).await.unwrap_err();
            assert_eq!(failed.is::<Declined>(), declined);
        }
    }

    #[test]
    fn a_label_is_searched_as_imap_spells_it() {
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
}
