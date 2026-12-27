use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::counting::{self, Count};
use super::last_counts::{Growth, LastCounts, Saved};
use crate::util::helper_child::Request;
use crate::util::jobs::StopFlag;

const LAST_IN_LINE: i32 = 19;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Told {
    pub(super) count: Count,
    pub(super) before: Option<Saved>,
    pub(super) growth: Option<Growth>,
}

pub(super) fn seconds_now() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
}

pub(super) fn count(request: Request) {
    if let Err(error) = rustix::process::nice(LAST_IN_LINE) {
        log::debug!("storage: the count keeps its place in line: {error}");
    }
    let before = LastCounts::read();
    counting::counted(&StopFlag::default(), |count| {
        let mut told = Told {
            count,
            before: before.newest().cloned(),
            growth: None,
        };
        if told.count.is_done {
            let counts = before.with(&told.count, seconds_now());
            told.before = counts.newest().cloned();
            told.growth = counts.growth(told.count.space.total);
            if let Err(error) = counts.save() {
                log::info!("storage: the count isn't kept: {error}");
            }
        }
        request.note(json!(told));
    });
    request.done(json!({}));
}
