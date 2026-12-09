use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

/// A mail not sent yet: a thread's answer being written, or a new mail.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    /// The mail it answers ("" for a new mail, or the thread's newest from someone else).
    pub message: String,
    /// It answers everyone the answered mail went to, not only its sender.
    pub everyone: bool,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    /// Its attachments, as files.
    pub files: Vec<String>,
}

impl Draft {
    /// Nothing written in it at all: saving it drops it.
    pub fn is_empty(&self) -> bool {
        [&self.to, &self.cc, &self.bcc, &self.files]
            .iter()
            .all(|list| list.is_empty())
            && self.subject.trim().is_empty()
            && self.text.trim().is_empty()
    }

    /// As the bus carries it: a dict, empty for none.
    pub(super) fn dict(found: Option<Self>) -> HashMap<String, OwnedValue> {
        let Some(draft) = found else {
            return HashMap::new();
        };
        let fields: [(&str, Value); 8] = [
            ("message", draft.message.into()),
            ("everyone", draft.everyone.into()),
            ("to", draft.to.into()),
            ("cc", draft.cc.into()),
            ("bcc", draft.bcc.into()),
            ("subject", draft.subject.into()),
            ("text", draft.text.into()),
            ("files", draft.files.into()),
        ];
        fields
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_string(), value.try_into_owned().ok()?)))
            .collect()
    }
}
