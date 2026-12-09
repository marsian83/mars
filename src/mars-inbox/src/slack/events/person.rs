use crate::clock::unix_now;
use std::sync::Arc;

use serde_json::Value;

use crate::slack::{Sl, people};

pub(super) async fn on_person_changed(sl: &Arc<Sl>, event: &Value) {
    if let Some(user) = event.get("user")
        && let Some((id, told)) = people::person_of(user, unix_now())
    {
        match sl.people.get(&id) {
            Some(was) => people::learn(sl, &id, people::merged(&was, user, told)).await,
            None if told.name != id => people::learn(sl, &id, told).await,
            None => {}
        }
    }
}

pub(super) async fn on_invalidated(sl: &Arc<Sl>, event: &Value) {
    if let Some(id) = event.pointer("/user/id").and_then(Value::as_str) {
        sl.people.stale(id);
        people::want(sl, vec![id.to_string()]).await;
    }
}
