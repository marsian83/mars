use std::time::{Duration, Instant};

use log::info;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::Sl;

const GROUPS_KEPT_FOR: Duration = Duration::from_mins(15);
const GROUPS_AGAIN: Duration = Duration::from_mins(1);

#[derive(Default)]
pub(crate) struct Groups {
    at: Option<Instant>,
    found: Vec<(String, String)>,
    failed: bool,
}

impl Groups {
    pub(crate) fn forget(&mut self) {
        self.at = None;
    }
}

pub(super) async fn groups(sl: &Sl) -> Vec<(String, String)> {
    {
        let kept = lock(&sl.groups);
        let kept_for = if kept.failed {
            GROUPS_AGAIN
        } else {
            GROUPS_KEPT_FOR
        };
        if kept.at.is_some_and(|at| at.elapsed() < kept_for) {
            return kept.found.clone();
        }
    }
    let Ok(api) = sl.api() else {
        return Vec::new();
    };
    let (found, failed) = match api
        .call(
            "usergroups.list",
            &[("include_disabled", "false"), ("include_users", "false")],
        )
        .await
    {
        Ok(answer) => (groups_of(&answer), false),
        Err(e) => {
            info!("user groups: {e:#}");
            (Vec::new(), true)
        }
    };
    *lock(&sl.groups) = Groups {
        at: Some(Instant::now()),
        found: found.clone(),
        failed,
    };
    found
}

pub(super) fn groups_of(answer: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = answer
        .get("usergroups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|g| g.get("date_delete").and_then(Value::as_i64).unwrap_or(0) == 0)
        .filter_map(|g| {
            let id = g.get("id").and_then(Value::as_str)?;
            let handle = g
                .get("handle")
                .and_then(Value::as_str)
                .filter(|h| !h.is_empty())?;
            Some((id.to_string(), handle.to_string()))
        })
        .collect();
    found.sort_by_key(|(_, handle)| handle.to_lowercase());
    found
}
