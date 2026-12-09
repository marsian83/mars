use crate::clock::unix_now;
use crate::lock::lock;
use std::collections::HashSet;
use std::sync::Arc;

use log::debug;
use serde_json::json;

use super::changes::wait_for_next;
use super::dnd_state::ask_dnd;
use super::watched::Watched;
use crate::slack::{Sl, people};

pub(super) const MOST_SUBSCRIBED: usize = 500;

fn is_person(id: &str) -> bool {
    id.starts_with(['U', 'W'])
}

pub(super) fn subscription(watched: &[String], me: &str) -> Vec<String> {
    if watched.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    watched
        .iter()
        .map(String::as_str)
        .chain([me])
        .filter(|id| is_person(id) && seen.insert(*id))
        .take(MOST_SUBSCRIBED)
        .map(str::to_string)
        .collect()
}

fn subscribe_locked(sl: &Sl, known: &mut Watched, me: &str) {
    let ids = subscription(&known.people, me);
    if known.subscribed == ids {
        return;
    }
    if sl.send_frame(&json!({"type": "presence_sub", "ids": ids})) {
        debug!("presence of {} people", ids.len());
        known.subscribed = ids;
    }
}

pub(in crate::slack) fn connected(sl: &Arc<Sl>) {
    let me = sl.me_id();
    let unknown = {
        let mut known = lock(&sl.availability);
        known.subscribed.clear();
        subscribe_locked(sl, &mut known, &me);
        known.away_by_hand.is_none()
    };
    if unknown {
        let sl = Arc::clone(sl);
        tokio::spawn(async move { crate::slack::me::load_presence(&sl).await });
    }
}

fn wanted_people(people: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    people
        .iter()
        .filter(|id| is_person(id) && seen.insert(id.as_str()))
        .take(MOST_SUBSCRIBED)
        .cloned()
        .collect()
}

fn set_watched(sl: &Sl, wanted: Vec<String>, me: &str) -> Option<Vec<String>> {
    let mut watched = lock(&sl.availability);
    if watched.people == wanted {
        return None;
    }
    let newly: Vec<String> = wanted
        .iter()
        .filter(|id| !watched.people.contains(id))
        .cloned()
        .collect();
    let left: Vec<String> = watched
        .people
        .iter()
        .filter(|id| !wanted.contains(id))
        .cloned()
        .collect();
    for id in left.iter().chain(&newly) {
        watched.told.remove(id);
    }
    for id in left.iter().filter(|id| id.as_str() != me) {
        watched.presence.remove(id);
    }
    if wanted.is_empty() {
        watched.told.clear();
    }
    watched.people = wanted;
    subscribe_locked(sl, &mut watched, me);
    Some(newly)
}

pub(in crate::slack) fn watch(sl: &Arc<Sl>, people: &[String]) {
    let wanted = wanted_people(people);
    let me = sl.me_id();
    let Some(newly) = set_watched(sl, wanted, &me) else {
        return;
    };
    if newly.is_empty() {
        return;
    }
    let at = unix_now();
    for id in &newly {
        wait_for_next(sl, id, at);
    }
    let sl = Arc::clone(sl);
    tokio::spawn(async move {
        people::want(&sl, newly.clone()).await;
        ask_dnd(&sl, newly).await;
    });
}
