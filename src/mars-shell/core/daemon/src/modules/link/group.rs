use serde::Deserialize;
use serde_json::{Value, json};
use zbus::zvariant::Type;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Type)]
pub struct GroupState {
    state: String,
    detail: String,
}

impl GroupState {
    pub(super) fn json(&self) -> Value {
        if self.state.is_empty() {
            return Value::Null;
        }
        json!({"state": self.state, "detail": self.detail})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_that_is_not_running_is_null() {
        assert_eq!(GroupState::default().json(), Value::Null);
        let dead = GroupState {
            state: "error".into(),
            detail: "Can't share channel 149".into(),
        };
        assert_eq!(
            dead.json(),
            json!({"state": "error", "detail": "Can't share channel 149"})
        );
    }
}
