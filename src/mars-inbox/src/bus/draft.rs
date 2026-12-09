use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Draft {
    pub message: String,
    pub everyone: bool,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    pub files: Vec<String>,
}

impl Draft {
    pub(crate) fn is_empty(&self) -> bool {
        [&self.to, &self.cc, &self.bcc, &self.files]
            .iter()
            .all(|list| list.is_empty())
            && self.subject.trim().is_empty()
            && self.text.trim().is_empty()
    }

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
