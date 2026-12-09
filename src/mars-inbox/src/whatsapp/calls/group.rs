use std::sync::Arc;

use anyhow::{Result, anyhow};
use log::info;
use whatsapp_rust::Jid;
use whatsapp_rust::voip::CallHandle;

use super::state::changed;
use crate::lock::lock;
use crate::whatsapp::{Wa, is_group, media};

type Person = (String, String, String, bool, String);

fn me(wa: &Wa) -> Vec<String> {
    wa.client()
        .ok()
        .map(|client| {
            [client.lid(), client.pn()]
                .into_iter()
                .flatten()
                .map(|jid| jid.to_non_ad_string())
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn others_in(wa: &Wa, handle: &CallHandle) -> bool {
    let me = me(wa);
    let Some(state) = handle.group_state() else {
        return false;
    };
    state.snapshot().is_some_and(|snapshot| {
        snapshot
            .participants
            .iter()
            .any(|p| p.is_connected() && !me.contains(&p.jid.to_non_ad_string()))
    })
}

pub(super) fn log_roster(id: &str, handle: &CallHandle) {
    let Some(state) = handle.group_state() else {
        return;
    };
    let Some(snapshot) = state.snapshot() else {
        return;
    };
    let people: Vec<String> = snapshot
        .participants
        .iter()
        .map(|p| {
            format!(
                "{} {} {:?}",
                p.jid,
                p.state.as_deref().unwrap_or("?"),
                p.devices
            )
        })
        .collect();
    log::debug!("call {id}: roster {}", people.join(" | "));
}

fn names_of(people: &[Person]) -> String {
    let names: Vec<&str> = people.iter().map(|person| person.1.as_str()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [first, second] => format!("{first} & {second}"),
        [first, second, third] => format!("{first}, {second} & {third}"),
        [first, second, rest @ ..] => format!("{first}, {second} & {} others", rest.len()),
    }
}

pub(super) fn fetch_faces(wa: &Arc<Wa>, handle: &CallHandle) {
    let faceless: Vec<Jid> = match lock(&wa.calls.live).as_ref() {
        Some(live) => live
            .info
            .people
            .iter()
            .filter(|p| p.4.is_empty())
            .filter_map(|p| p.0.parse().ok())
            .collect(),
        None => return,
    };
    let Ok(client) = wa.client().cloned() else {
        return;
    };
    let (wa, handle) = (Arc::clone(wa), handle.clone());
    tokio::spawn(async move {
        let mut came = false;
        for jid in &faceless {
            came |= media::picture(&wa, &client, jid).await.is_some();
        }
        if came && update_people(&wa, &handle) {
            changed(&wa).await;
        }
    });
}

fn roster_of(wa: &Wa, handle: &CallHandle) -> Option<(Vec<Person>, bool)> {
    let state = handle.group_state()?;
    let me = me(wa);
    let raised: Vec<String> = state
        .raised_hands()
        .iter()
        .map(Jid::to_non_ad_string)
        .collect();
    let mut people = Vec::new();
    let mut hand = false;
    if let Some(snapshot) = state.snapshot() {
        for person in &snapshot.participants {
            let id = person.jid.to_non_ad_string();
            let up = raised.contains(&id);
            if me.contains(&id) {
                hand = up;
                continue;
            }
            let name = wa.store.name_of(&id, "", true);
            let picture = media::cached_picture(&wa.pictures, &id);
            people.push((
                id,
                name,
                person.state.clone().unwrap_or_default(),
                up,
                picture,
            ));
        }
    }
    Some((people, hand))
}

pub(super) fn update_people(wa: &Wa, handle: &CallHandle) -> bool {
    let Some((people, hand)) = roster_of(wa, handle) else {
        return false;
    };
    let mut slot = lock(&wa.calls.live);
    let Some(live) = slot.as_mut() else {
        return false;
    };
    let moved = live.info.people != people || live.info.hand != hand || !live.info.group;
    if !is_group(&live.info.chat) && !people.is_empty() {
        live.info.name = names_of(&people);
    }
    live.info.people = people;
    live.info.hand = hand;
    live.info.group = true;
    moved
}

pub(in crate::whatsapp) async fn raise_hand(wa: &Arc<Wa>, raised: bool) -> Result<()> {
    let handle = wa.calls.handle_or_err()?;
    handle
        .set_hand_raised(raised)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    if let Some(live) = lock(&wa.calls.live).as_mut() {
        live.info.hand = raised;
    }
    changed(wa).await;
    Ok(())
}

pub(in crate::whatsapp) fn react(wa: &Arc<Wa>, emoji: &str) -> Result<()> {
    let handle = wa.calls.handle_or_err()?;
    handle.send_reaction(emoji).map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

pub(in crate::whatsapp) async fn add_person(wa: &Arc<Wa>, person: &str) -> Result<()> {
    let handle = wa.calls.handle_or_err()?;
    let jid: Jid = person.parse().map_err(|e| anyhow!("{person}: {e}"))?;
    let listed = lock(&wa.calls.live)
        .as_ref()
        .is_some_and(|live| live.info.people.iter().any(|p| p.0 == person));
    let done = if listed {
        handle.ring_participant(&jid).await
    } else {
        handle.invite_participant(&jid).await
    };
    done.map_err(|e| anyhow!("{e}"))?;
    let did = if listed { "rang again" } else { "invited" };
    info!("call {}: {did} someone", handle.call_id());
    log::debug!("call {}: {did} {person}", handle.call_id());
    if let Some(live) = lock(&wa.calls.live).as_mut() {
        live.info.group = true;
    }
    update_people(wa, &handle);
    changed(wa).await;
    fetch_faces(wa, &handle);
    Ok(())
}
