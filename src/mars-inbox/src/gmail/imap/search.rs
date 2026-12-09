use std::collections::HashSet;

use anyhow::Result;

use super::session::{Session, bounded};
use super::utf7::to_utf7;

pub(crate) const DRAFTS: &str = "OR DRAFT X-GM-LABELS \"\\\\Draft\"";

pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub(crate) fn gmail_search(query: &str) -> String {
    format!("X-GM-RAW {}", quoted(&query.replace(['\r', '\n'], " ")))
}

pub(crate) async fn search(session: &mut Session, criteria: &str) -> Result<Vec<u32>> {
    let found: HashSet<u32> = bounded(async { Ok(session.uid_search(criteria).await?) }).await?;
    let mut uids: Vec<u32> = found.into_iter().collect();
    uids.sort_unstable();
    Ok(uids)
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
    use super::{any_of, gmail_search, labelled, uid_set};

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
