use crate::clock::unix_now;
use std::sync::Arc;

use anyhow::Result;
use log::{debug, warn};
use serde_json::{Value, json};

use super::learn::learn;
use super::person::{Person, person_of};
use crate::slack::Sl;
use crate::slack::api::Unavailable;

const BATCH: usize = 100;

pub(in crate::slack) async fn want(sl: &Arc<Sl>, ids: Vec<String>) {
    let wanted = sl.people.wanted(&ids, unix_now());
    for batch in wanted.chunks(BATCH) {
        match fetch(sl, batch).await {
            Ok(users) => {
                let got: Vec<(String, Person)> = users
                    .iter()
                    .filter_map(|user| person_of(user, unix_now()))
                    .collect();
                let missing: Vec<String> = batch
                    .iter()
                    .filter(|id| !got.iter().any(|(got, _)| got == *id))
                    .cloned()
                    .collect();
                sl.people.unask(&missing);
                for (id, person) in got {
                    learn(sl, &id, person).await;
                }
                sl.people.save();
            }
            Err(e) => {
                sl.people.unask(batch);
                warn!("fetching {} people: {e:#}", batch.len());
            }
        }
    }
}

async fn fetch(sl: &Sl, ids: &[String]) -> Result<Vec<Value>> {
    let api = sl.api()?;
    let updated: serde_json::Map<String, Value> =
        ids.iter().map(|id| (id.clone(), json!(0))).collect();
    let body = json!({"check_interaction": true, "include_profile_only_users": true, "updated_ids": updated});
    match api.edge("users/info", body).await {
        Ok(answer) => {
            if let Some(results) = answer.get("results").and_then(Value::as_array) {
                return Ok(results.clone());
            }
        }
        Err(e) if e.is::<Unavailable>() => {}
        Err(e) => debug!("edge users/info: {e:#}"),
    }
    let joined = ids.join(",");
    let answer = api
        .call(
            "users.info",
            &[("users", &joined), ("include_locale", "false")],
        )
        .await?;
    if let Some(users) = answer.get("users").and_then(Value::as_array) {
        return Ok(users.clone());
    }
    Ok(answer.get("user").into_iter().cloned().collect())
}
