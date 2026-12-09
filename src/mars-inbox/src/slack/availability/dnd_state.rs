use crate::lock::lock;
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{debug, info};
use serde_json::Value;

use super::changes::changed;
use super::dnd::Dnd;
use crate::slack::Sl;
use crate::slack::api::{Api, Failed, is_code};

const DND_BATCH: usize = 100;
const DND_FRESH_FOR: Duration = Duration::from_mins(30);
const DND_BACK_OFF: Duration = Duration::from_mins(5);
const DND_REFUSALS: [&str; 7] = [
    "not_allowed",
    "not_allowed_token_type",
    "missing_scope",
    "unknown_method",
    "team_is_restricted",
    "enterprise_is_restricted",
    "method_deprecated",
];

fn claim_unasked(sl: &Sl, people: Vec<String>) -> Option<Vec<String>> {
    let mut watched = lock(&sl.availability);
    if watched.dnd_refused
        || watched
            .dnd_waits_until
            .is_some_and(|until| until > Instant::now())
    {
        return None;
    }
    let fresh = |at: &Instant| at.elapsed() < DND_FRESH_FOR;
    let asking: Vec<String> = people
        .into_iter()
        .filter(|id| !watched.dnd_asked.get(id).is_some_and(fresh))
        .collect();
    for id in &asking {
        watched.dnd_asked.insert(id.clone(), Instant::now());
    }
    Some(asking)
}

async fn team_info(sl: &Sl, api: &Api, users: &[String]) -> anyhow::Result<Value> {
    let users = users.join(",");
    loop {
        let with_team = lock(&sl.availability).dnd_with_team;
        let mut form = vec![("users", users.as_str())];
        if with_team {
            form.push(("team_id", api.team.as_str()));
        }
        match api.call("dnd.teamInfo", &form).await {
            Err(e) if is_code(&e, "missing_argument") && !with_team => {
                debug!("dnd.teamInfo wants the workspace named");
                lock(&sl.availability).dnd_with_team = true;
            }
            answer => return answer,
        }
    }
}

async fn record_dnd(sl: &Arc<Sl>, answer: &Value) {
    let Some(users) = answer.get("users").and_then(Value::as_object) else {
        return;
    };
    for (id, dnd) in users {
        lock(&sl.availability).dnd.insert(id.clone(), Dnd::of(dnd));
        changed(sl, id).await;
    }
}

pub(super) async fn ask_dnd(sl: &Arc<Sl>, people: Vec<String>) {
    let Some(asking) = claim_unasked(sl, people) else {
        return;
    };
    let Ok(api) = sl.api() else {
        unask(sl, &asking);
        return;
    };
    for (n, batch) in asking.chunks(DND_BATCH).enumerate() {
        match team_info(sl, &api, batch).await {
            Ok(answer) => record_dnd(sl, &answer).await,
            Err(e) if e.is::<Failed>() && DND_REFUSALS.iter().any(|code| is_code(&e, code)) => {
                info!("dnd.teamInfo: {e:#}; not asked again");
                lock(&sl.availability).dnd_refused = true;
                return;
            }
            Err(e) => {
                debug!("dnd.teamInfo: {e:#}; waiting a while");
                unask(sl, &asking[n * DND_BATCH..]);
                lock(&sl.availability).dnd_waits_until = Some(Instant::now() + DND_BACK_OFF);
                return;
            }
        }
    }
}

fn unask(sl: &Sl, ids: &[String]) {
    let mut watched = lock(&sl.availability);
    for id in ids {
        watched.dnd_asked.remove(id);
    }
}

pub(in crate::slack) async fn set_dnd(sl: &Arc<Sl>, id: &str, dnd: Dnd) {
    lock(&sl.availability).dnd.insert(id.to_string(), dnd);
    changed(sl, id).await;
}

pub(in crate::slack) fn dnd_of(sl: &Sl, id: &str) -> Dnd {
    lock(&sl.availability)
        .dnd
        .get(id)
        .cloned()
        .unwrap_or_default()
}

pub(in crate::slack) async fn on_dnd(sl: &Arc<Sl>, event: &Value) {
    let Some(status) = event.get("dnd_status") else {
        return;
    };
    let id = event
        .get("user")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map_or_else(|| sl.me_id(), str::to_string);
    set_dnd(sl, &id, Dnd::of(status)).await;
}
