//! A mail's attachments and its original, as files in the cache: fetched whole from Gmail
//! the first time one is asked for, each mail in a folder of its own.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use sha2::{Digest, Sha256};

use super::imap::{self, WHOLE, uid_set};
use super::{Gm, mail, sync};
use crate::store::hex;

/// The mail's own folder (its id can hold any character, so it's named by a hash of it).
fn folder(gm: &Gm, message: &str) -> PathBuf {
    gm.media
        .join(&hex(&Sha256::digest(message.as_bytes()))[..16])
}

/// A name a sender chose, made safe to be a file's.
fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| if c == '/' || c == '\0' { '_' } else { c })
        .collect();
    match safe.trim_start_matches('.') {
        "" => "attachment".to_string(),
        rest => rest.to_string(),
    }
}

async fn whole(gm: &Gm, message: &str) -> Result<Vec<u8>> {
    gm.with_session(async |session, _| {
        let uids = sync::uids_of(session, message).await?;
        let rows = imap::fetch(session, &uid_set(&uids[..1]), WHOLE, "").await?;
        rows.into_iter()
            .next()
            .map(|row| row.data)
            .ok_or_else(|| anyhow!("Gmail sent nothing for this mail"))
    })
    .await
}

/// The file `name` in `dir`, made once: written beside it and moved into place whole, so a
/// fetch cut short never leaves half a file to be opened later.
async fn kept_or(
    dir: &Path,
    name: &str,
    make: impl AsyncFnOnce() -> Result<Vec<u8>>,
) -> Result<String> {
    let path = dir.join(name);
    if !tokio::fs::try_exists(&path).await? {
        let bytes = make().await?;
        tokio::fs::create_dir_all(dir).await?;
        let partial = dir.join(".partial");
        tokio::fs::write(&partial, bytes).await?;
        tokio::fs::rename(&partial, &path).await?;
    }
    Ok(path.to_string_lossy().into_owned())
}

pub async fn attachment(gm: &Gm, chat: &str, message: &str, index: u32) -> Result<String> {
    let mail = gm.kept(chat, message)?;
    let (name, _, _) = mail
        .attachments
        .get(index as usize)
        .ok_or_else(|| anyhow!("no such attachment"))?;
    let dir = folder(gm, message).join(index.to_string());
    kept_or(&dir, &file_name(name), async || {
        let raw = whole(gm, message).await?;
        mail::attachment(&raw, index).ok_or_else(|| anyhow!("the attachment isn't in the mail"))
    })
    .await
}

/// Every attachment of a mail in hand (`raw`, whole) as a file, in order.
pub async fn keep_attachments(
    gm: &Gm,
    message: &str,
    raw: &[u8],
    attachments: &[(String, String, u64)],
) -> Result<Vec<String>> {
    let mut kept = Vec::new();
    for (index, (name, _, _)) in attachments.iter().enumerate() {
        let dir = folder(gm, message).join(index.to_string());
        let path = kept_or(&dir, &file_name(name), async || {
            mail::attachment(raw, index as u32)
                .ok_or_else(|| anyhow!("the attachment isn't in the mail"))
        })
        .await?;
        kept.push(path);
    }
    Ok(kept)
}

pub async fn original(gm: &Gm, message: &str) -> Result<String> {
    kept_or(&folder(gm, message), "original.html", async || {
        let raw = whole(gm, message).await?;
        mail::original(&raw)
            .map(String::into_bytes)
            .ok_or_else(|| anyhow!("Gmail's copy of the mail can't be read"))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn a_sender_s_file_name_stays_inside_its_folder() {
        assert_eq!(file_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!(file_name("menu.pdf"), "menu.pdf");
        assert_eq!(file_name(".."), "attachment");
    }
}
