use serde_json::Value;

use super::settings_file::Entry;
use crate::mailbox::CmdError;

pub struct Choice {
    pub key: &'static str,
    pub names: &'static [&'static str],
    pub default: &'static str,
}

impl Choice {
    pub fn entry(&self, asked: &Value) -> Result<Entry, CmdError> {
        let name = asked
            .as_str()
            .filter(|name| self.names.contains(name))
            .ok_or_else(|| {
                CmdError::bad_request(format!("{}: one of {}", self.key, self.names.join(", ")))
            })?;
        Ok(Entry::Text(name.to_string()))
    }

    #[must_use]
    pub fn in_effect(&self, saved: Option<&str>) -> &'static str {
        self.names
            .iter()
            .copied()
            .find(|name| Some(*name) == saved)
            .unwrap_or(self.default)
    }
}
