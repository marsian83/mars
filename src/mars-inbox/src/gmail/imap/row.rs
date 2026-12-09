use async_imap::imap_proto::AttributeValue;

use super::utf7::from_utf7;

#[derive(Debug, Default, Clone)]
pub(crate) struct Row {
    pub uid: u32,
    pub thread: u64,
    pub gmail_id: u64,
    pub modseq: u64,
    pub seen: bool,
    pub flagged: bool,
    pub draft: bool,
    pub labels: Vec<String>,
    pub data: Vec<u8>,
}

impl Row {
    pub(crate) fn in_inbox(&self) -> bool {
        self.labels.iter().any(|label| label == "\\Inbox")
    }

    pub(super) fn of(attributes: &[AttributeValue]) -> Self {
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

fn unquoted(label: &str) -> String {
    label.replace("\\\\", "\\").replace("\\\"", "\"")
}

#[cfg(test)]
mod tests {
    use super::unquoted;

    #[test]
    fn a_quoted_system_label_reads_as_gmail_means_it() {
        assert_eq!(unquoted(r"\\Inbox"), r"\Inbox");
        assert_eq!(unquoted(r#"Muy \"Importante\""#), r#"Muy "Importante""#);
    }
}
