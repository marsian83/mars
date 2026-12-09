//! Slack Connect: people and channels of other companies, marked with the company's name.
//! A workspace's name comes from `team.info`, asked once per workspace and kept in the
//! store; until it answers the mark is left off, and lists are reloaded once it's here.

use std::collections::HashMap;
use std::time::Duration;

use log::debug;
use serde_json::Value;

use super::Sl;

/// What is known of other workspaces: (id -> name, "" while being asked).
pub type Names = HashMap<String, String>;

const KEPT_AS: &str = "orgs";
/// A workspace whose name Slack didn't give is asked again after this long.
const ASK_AGAIN: Duration = Duration::from_secs(900);

/// The other company a channel is shared with, from how Slack describes it: the first of
/// its teams that isn't `ours`.
pub fn shared_with(conversation: &Value, ours: &str) -> Option<String> {
    let flag = |key: &str| {
        conversation
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    if !flag("is_ext_shared") {
        return None;
    }
    ["connected_team_ids", "shared_team_ids"]
        .iter()
        .filter_map(|key| conversation.get(*key).and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .chain(conversation.get("context_team_id").and_then(Value::as_str))
        .find(|team| !team.is_empty() && *team != ours)
        .map(str::to_string)
}

/// Workspaces' names as the store keeps them.
pub fn load(sl: &Sl) {
    let kept: Names = sl
        .store
        .meta(KEPT_AS)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    sl.orgs
        .lock()
        .unwrap()
        .extend(kept.into_iter().filter(|(_, name)| !name.is_empty()));
}

/// The company of workspace `team`, "" for yours (or until `team.info` answers).
pub fn name(sl: &Sl, team: &str) -> String {
    let ours = sl.store.meta("team").unwrap_or_default();
    if team.is_empty() || team == ours || ours.is_empty() {
        return String::new();
    }
    {
        let mut known = sl.orgs.lock().unwrap();
        if let Some(name) = known.get(team) {
            return name.clone();
        }
        known.insert(team.to_string(), String::new());
    }
    let Ok(sl) = sl.arc() else {
        return String::new();
    };
    let team = team.to_string();
    tokio::spawn(async move {
        let asked = match sl.api() {
            Ok(api) => api.call("team.info", &[("team", &team)]).await,
            Err(e) => Err(e),
        };
        let name = match asked {
            Ok(answer) => answer
                .pointer("/team/name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            Err(e) => {
                debug!("the workspace {team}: {e:#}");
                String::new()
            }
        };
        if name.is_empty() {
            tokio::time::sleep(ASK_AGAIN).await;
            let mut known = sl.orgs.lock().unwrap();
            if known.get(&team).is_some_and(String::is_empty) {
                known.remove(&team);
            }
            return;
        }
        let kept = {
            let mut known = sl.orgs.lock().unwrap();
            known.insert(team, name);
            serde_json::to_string(&*known).unwrap_or_default()
        };
        let _ = sl.store.set_meta(KEPT_AS, &kept);
        if let Some(bus) = sl.bus.get() {
            bus.history("").await;
        }
    });
    String::new()
}

/// The company of a person, "" for one of yours.
pub fn of_person(sl: &Sl, id: &str) -> String {
    let team = sl.people.get(id).map(|p| p.team).unwrap_or_default();
    name(sl, &team)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_shared_channels_other_company() {
        let shared = json!({"id": "C1", "is_ext_shared": true, "context_team_id": "T1", "connected_team_ids": ["T1", "T2"]});
        assert_eq!(shared_with(&shared, "T1").as_deref(), Some("T2"));
        let ours = json!({"id": "C2", "is_ext_shared": false, "shared_team_ids": ["T1"]});
        assert_eq!(shared_with(&ours, "T1"), None);
        let only_theirs = json!({"id": "C3", "is_ext_shared": true, "context_team_id": "T9"});
        assert_eq!(shared_with(&only_theirs, "T1").as_deref(), Some("T9"));
    }

    #[test]
    fn names_kept_and_yours_left_unmarked() {
        let sl = Sl::for_tests(crate::store::Store::in_memory().unwrap());
        sl.store.set_meta("team", "T1").unwrap();
        sl.store.set_meta(KEPT_AS, r#"{"T2":"Acme"}"#).unwrap();
        load(&sl);
        assert_eq!(name(&sl, "T2"), "Acme");
        assert_eq!(name(&sl, "T1"), "");
        assert_eq!(name(&sl, ""), "");
    }
}
