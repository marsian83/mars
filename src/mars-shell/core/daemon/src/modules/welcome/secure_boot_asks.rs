use std::mem;

use serde_json::Value;

#[derive(Debug, Default)]
pub(super) struct SecureBootAsks {
    retry_due: bool,
}

impl SecureBootAsks {
    pub(super) fn welcome_opened(&mut self) {
        self.retry_due = true;
    }

    #[must_use]
    pub(super) fn read_now(&mut self, told: Option<&Value>) -> bool {
        let Some(told) = told else {
            return false;
        };
        if told.get("read").and_then(Value::as_bool) == Some(false) {
            return true;
        }
        told.get("unavailable").is_some_and(Value::is_string) && mem::take(&mut self.retry_due)
    }
}
