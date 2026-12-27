use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::counting::{self, Count, Pace};
use super::last_counts::{Growth, LastCounts, Saved};
use crate::util::disk_space::DiskSpace;
use crate::util::helper_child::Request;
use crate::util::jobs::StopFlag;
use crate::util::xdg;

pub(super) const KNOWN_FREE: &str = "free";
pub(super) const WAITED_FOR: &str = "waited_for";
const LAST_IN_LINE: i32 = 19;
const LOOK_EVERY: Duration = Duration::from_secs(5);
const LONGEST_REST: Duration = Duration::from_mins(2);
const RESTS_FOR_COUNTS: u32 = 10;
const WORTH_COUNTING_AGAIN: u64 = 200_000_000;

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
    if request.args[WAITED_FOR] == true {
        tell_a_count(&request, Pace::SomebodyWaits);
        request.done(json!({}));
        return;
    }
    goes_last();
    let mut free_when_counted = request.args[KNOWN_FREE].as_u64();
    loop {
        let mut rest = LOOK_EVERY;
        if free_when_counted.is_none_or(has_moved) {
            let started = Instant::now();
            free_when_counted = tell_a_count(&request, Pace::LetsOthersGoFirst);
            rest = (started.elapsed() * RESTS_FOR_COUNTS).clamp(LOOK_EVERY, LONGEST_REST);
        }
        thread::sleep(rest);
    }
}

fn goes_last() {
    if let Err(error) = rustix::process::nice(LAST_IN_LINE) {
        log::debug!("storage: the count keeps its place in line: {error}");
    }
}

fn has_moved(free_when_counted: u64) -> bool {
    let now = DiskSpace::of(&xdg::home());
    now.is_ok_and(|now| now.free.abs_diff(free_when_counted) >= WORTH_COUNTING_AGAIN)
}

fn tell_a_count(request: &Request, pace: Pace) -> Option<u64> {
    let mut free = None;
    let before = LastCounts::read();
    counting::counted(pace, &StopFlag::default(), |count| {
        free = Some(count.space.free);
        let mut told = Told {
            count,
            before: before.newest().cloned(),
            growth: None,
        };
        if told.count.is_done {
            let counts = before.with(&told.count, seconds_now());
            let now = counts.newest();
            told.growth = now.and_then(|now| before.growth_until(now, told.count.space.total));
            told.before = now.cloned();
            if let Err(error) = counts.save() {
                log::info!("storage: the count isn't kept: {error}");
            }
        }
        request.note(json!(told));
    });
    free
}
