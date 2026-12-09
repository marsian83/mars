use crate::clock::unix_now;
use crate::lock::lock;
use std::sync::Arc;
use std::time::Duration;

use super::shown::{me, of};
use crate::slack::Sl;

fn told_of(sl: &Sl, id: &str, me: &str) -> bool {
    let watched = lock(&sl.availability);
    !watched.people.is_empty() && (id == me || watched.people.iter().any(|p| p == id))
}

pub(in crate::slack) async fn changed(sl: &Arc<Sl>, id: &str) {
    let at = unix_now();
    let own = sl.me_id();
    let me_now = (id == own).then(|| me(sl, at));
    if let Some(me_now) = me_now {
        let changed = lock(&sl.availability).told_me.replace(me_now.clone()) != Some(me_now);
        if changed && let Some(bus) = sl.bus.get() {
            bus.me_changed().await;
        }
    }
    if told_of(sl, id, &own) {
        let shown = of(sl, id, at);
        let changed = lock(&sl.availability)
            .told
            .insert(id.to_string(), shown.clone())
            .as_ref()
            != Some(&shown);
        if changed && let Some(bus) = sl.bus.get() {
            bus.availability(id, shown).await;
        }
    }
    wait_for_next(sl, id, at);
}

fn next_change(sl: &Sl, id: &str, now: i64) -> Option<i64> {
    let person = sl.people.get(id).unwrap_or_default();
    let dnd = lock(&sl.availability)
        .dnd
        .get(id)
        .and_then(|dnd| dnd.next_change(now));
    [
        Some(person.status_until),
        person.huddling.then_some(person.huddle_until),
        dnd,
    ]
    .into_iter()
    .flatten()
    .filter(|at| *at > now)
    .min()
}

pub(super) fn wait_for_next(sl: &Arc<Sl>, id: &str, now: i64) {
    let Some(next) = next_change(sl, id, now) else {
        return;
    };
    {
        let mut watched = lock(&sl.availability);
        if watched
            .due
            .get(id)
            .is_some_and(|due| *due <= next && *due > now)
        {
            return;
        }
        watched.due.insert(id.to_string(), next);
    }
    let (sl, id) = (Arc::clone(sl), id.to_string());
    let wait = Duration::from_secs(u64::try_from((next - now).max(0)).unwrap_or(0) + 1);
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        let due = {
            let mut watched = lock(&sl.availability);
            let due = watched.due.get(&id) == Some(&next);
            if due {
                watched.due.remove(&id);
            }
            due
        };
        if due {
            changed(&sl, &id).await;
        }
    });
}
