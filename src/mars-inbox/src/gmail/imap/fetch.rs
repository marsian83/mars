use std::sync::LazyLock;

use anyhow::Result;
use async_imap::error::Error as ImapError;
use async_imap::imap_proto::{Response, Status};

use super::Row;
use super::refused::Declined;
use super::session::{Session, bounded};

pub(crate) const OUTLINE: &str =
    "UID X-GM-THRID X-GM-MSGID FLAGS X-GM-LABELS BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)]";
pub(crate) const WHOLE: &str = "UID X-GM-THRID X-GM-MSGID FLAGS X-GM-LABELS BODY.PEEK[]";
pub(crate) const THREADS: &str = "UID X-GM-THRID";
pub(crate) const CHANGES: &str = "UID X-GM-THRID FLAGS X-GM-LABELS";
pub(crate) const PARTIAL: usize = 64 * 1024;
pub(crate) static SHALLOW: LazyLock<String> = LazyLock::new(|| {
    format!("UID X-GM-THRID X-GM-MSGID FLAGS X-GM-LABELS BODY.PEEK[]<0.{PARTIAL}>")
});

pub(crate) async fn fetch(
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
                    let said = outcome.information.as_deref().unwrap_or("refused");
                    return Err(Declined(format!("fetching: {said}")).into());
                }
                return Ok(rows);
            }
            _ => {}
        }
    }
}
