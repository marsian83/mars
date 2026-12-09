use crate::lock::lock;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};

use super::Gm;
use super::imap::{self, Folders, Row, Session};

pub(super) const STARRED: u32 = 1;
pub(super) const SENT: u32 = 2;
pub(super) const DRAFTS: u32 = 3;
pub(super) const IMPORTANT: u32 = 4;
pub(super) const FIRST_LABEL: u32 = 1000;
const LIST_EVERY: Duration = Duration::from_mins(10);

pub(super) fn id_of(label: &str) -> u32 {
    let hash = label.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    FIRST_LABEL + hash % (u32::MAX - FIRST_LABEL)
}

pub(super) fn list(gm: &Gm) -> Vec<(u32, String, u32)> {
    let drafts = *lock(&gm.drafts);
    let mut folders = vec![
        (STARRED, "Starred".to_string(), 0),
        (SENT, "Sent".to_string(), 0),
        (DRAFTS, "Drafts".to_string(), drafts),
        (IMPORTANT, "Important".to_string(), 0),
    ];
    for label in gm.folders().labels {
        folders.push((
            id_of(&label),
            label.clone(),
            gm.store.unread_labelled(&label),
        ));
    }
    folders
}

pub(super) fn criteria(folders: &Folders, folder: u32) -> Option<String> {
    match folder {
        STARRED => Some(imap::gmail_search("is:starred")),
        SENT => Some(imap::gmail_search("in:sent")),
        DRAFTS => Some(imap::DRAFTS.to_string()),
        IMPORTANT => Some(imap::gmail_search("is:important")),
        _ => folders
            .labels
            .iter()
            .find(|label| id_of(label) == folder)
            .map(|label| imap::labelled(label)),
    }
}

pub(super) fn of_thread<'a>(
    rows: impl IntoIterator<Item = &'a Row>,
    folders: &Folders,
) -> Vec<String> {
    let mut labels: Vec<String> = rows
        .into_iter()
        .flat_map(|row| row.labels.iter())
        .filter(|label| {
            !label.starts_with('\\')
                && (folders.labels.is_empty() || folders.labels.contains(label))
        })
        .cloned()
        .collect();
    labels.sort_by_key(|label| label.to_lowercase());
    labels.dedup();
    labels
}

pub(super) async fn refresh(gm: &Gm, session: &mut Session) -> Result<()> {
    let due = lock(&gm.labels_listed).is_none_or(|at| at.elapsed() >= LIST_EVERY);
    if !due {
        return Ok(());
    }
    let found = Folders::find(session).await?;
    *lock(&gm.labels_listed) = Some(Instant::now());
    let changed = {
        let mut folders = lock(&gm.folders);
        let changed = folders.labels != found.labels;
        folders.labels = found.labels;
        changed
    };
    if changed && let Some(bus) = gm.bus.get() {
        bus.history("").await;
    }
    Ok(())
}

fn named(folders: &Folders, label: &str) -> Result<String> {
    let id = label.parse::<u32>().ok();
    folders
        .labels
        .iter()
        .find(|known| known.as_str() == label || id == Some(id_of(known)))
        .cloned()
        .ok_or_else(|| anyhow!("Gmail has no label “{label}”"))
}

pub(super) async fn label(gm: &Gm, chat: &str, label: &str, on: bool) -> Result<()> {
    let label = named(&gm.folders(), label)?;
    let change = format!(
        "{}X-GM-LABELS ({})",
        if on { "+" } else { "-" },
        imap::quoted(&imap::to_utf7(&label))
    );
    gm.with_session(async |session, _| {
        let uids = imap::search(session, &format!("X-GM-THRID {chat}")).await?;
        imap::store(session, &uids, &change).await
    })
    .await?;
    let mut labels = gm
        .store
        .chat(chat)?
        .map(|found| found.labels)
        .unwrap_or_default();
    labels.retain(|known| *known != label);
    if on {
        labels.push(label);
        labels.sort_by_key(|label| label.to_lowercase());
    }
    gm.store.set_labels(chat, &labels)?;
    gm.chat_changed(chat).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{FIRST_LABEL, Folders, Row, criteria, id_of, named, of_thread};

    fn folders() -> Folders {
        Folders {
            labels: vec!["Notes".into(), "Work/Clients".into()],
            ..Folders::default()
        }
    }

    #[test]
    fn a_label_s_id_is_its_own_and_stays() {
        assert_eq!(id_of("Notes"), id_of("Notes"));
        assert_ne!(id_of("Notes"), id_of("notes"));
        assert!(id_of("Work/Clients") >= FIRST_LABEL);
        assert!(id_of("") >= FIRST_LABEL);
    }

    #[test]
    fn each_folder_is_searched_as_gmail_searches_it() {
        assert_eq!(criteria(&folders(), 1).unwrap(), "X-GM-RAW \"is:starred\"");
        assert_eq!(
            criteria(&folders(), 3).unwrap(),
            "OR DRAFT X-GM-LABELS \"\\\\Draft\""
        );
        assert_eq!(
            criteria(&folders(), id_of("Work/Clients")).unwrap(),
            "X-GM-LABELS \"Work/Clients\""
        );
        assert_eq!(criteria(&folders(), 999), None);
    }

    #[test]
    fn a_thread_s_labels_are_the_account_s_own() {
        let rows = [
            Row {
                labels: vec!["\\Inbox".into(), "Work/Clients".into()],
                ..Row::default()
            },
            Row {
                labels: vec![
                    "Notes".into(),
                    "\\Important".into(),
                    "Work/Clients".into(),
                    "Gone".into(),
                ],
                ..Row::default()
            },
        ];
        assert_eq!(of_thread(&rows, &folders()), ["Notes", "Work/Clients"]);
        assert_eq!(
            of_thread(&rows, &Folders::default()),
            ["Gone", "Notes", "Work/Clients"]
        );
    }

    #[test]
    fn a_label_is_named_or_given_by_its_id() {
        assert_eq!(named(&folders(), "Notes").unwrap(), "Notes");
        assert_eq!(
            named(&folders(), &id_of("Work/Clients").to_string()).unwrap(),
            "Work/Clients"
        );
        assert!(named(&folders(), "Elsewhere").is_err());
    }
}
