use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use mars_core_proto::{FromCore, list, patch};
use serde_json::Value;

use super::client::{Client, ClientId};
use super::follower::followed;
use super::held_ui_event::{HOLD_UI, HeldUiEvent};
use super::hub_handle::Hub;
use super::inner::first_publish;
use super::line::line;
use super::outgoing::{Outgoing, list_change, rows_in};
use super::topic::{Topic, unknown_topic};

impl Hub {
    pub fn set_state(&self, topic: &str, mut value: Value) {
        patch::normalize(&mut value);
        let mut hub = self.lock();
        let hub = &mut *hub;
        let Some(entry) = hub.topics.get_mut(topic) else {
            return unknown_topic(topic);
        };
        if !entry.published {
            entry.value = Arc::new(value);
            return first_publish(hub, topic);
        }
        let Some(change) = patch::diff(&entry.value, &value) else {
            return;
        };
        entry.value = Arc::new(value);
        entry.seq += 1;
        followed(&hub.followers, topic);
        if entry.subs.is_empty() {
            return;
        }
        let msg = line(&FromCore::Set {
            topic: topic.into(),
            seq: entry.seq,
            data: Cow::Owned(change),
        });
        for id in &entry.subs {
            if let Some(connection) = hub.clients.get(id) {
                connection
                    .out
                    .push_change(topic, Outgoing::Line(Arc::clone(&msg)));
            }
        }
    }

    pub fn merge_state(&self, topic: &str, change: &Value) {
        let Some(mut value) = self.get(topic) else {
            return unknown_topic(topic);
        };
        patch::apply(&mut value, change);
        self.set_state(topic, value);
    }

    pub fn set_list(&self, topic: &str, mut rows: Vec<Value>) {
        for row in &mut rows {
            patch::normalize(row);
        }
        let new = Arc::new(Value::Array(rows));
        while let Some(base) = self.list_to_diff(topic, &new) {
            let ops = list::diff(rows_in(&base.old), rows_in(&new));
            let diffed = match (ops.is_empty(), base.followed) {
                (true, _) => Diffed::Same,
                (false, false) => Diffed::Unfollowed,
                (false, true) => Diffed::Changed(list_change(topic, base.seq + 1, ops, &new)),
            };
            if self.commit_list(topic, &base, &new, diffed) {
                return;
            }
        }
    }

    fn list_to_diff(&self, topic: &str, new: &Arc<Value>) -> Option<ListBase> {
        let mut hub = self.lock();
        let hub = &mut *hub;
        let Some(entry) = hub.topics.get_mut(topic) else {
            unknown_topic(topic);
            return None;
        };
        if !entry.published {
            entry.value = Arc::clone(new);
            first_publish(hub, topic);
            return None;
        }
        Some(ListBase {
            old: Arc::clone(&entry.value),
            seq: entry.seq,
            followed: !entry.subs.is_empty(),
        })
    }

    fn commit_list(&self, topic: &str, base: &ListBase, new: &Arc<Value>, diffed: Diffed) -> bool {
        let mut hub = self.lock();
        let hub = &mut *hub;
        let Some(entry) = hub.topics.get_mut(topic) else {
            return true;
        };
        let unchanged = entry.published
            && entry.seq == base.seq
            && Arc::ptr_eq(&entry.value, &base.old)
            && entry.subs.is_empty() != base.followed;
        if !unchanged {
            return false;
        }
        if matches!(diffed, Diffed::Same) {
            return true;
        }
        entry.value = Arc::clone(new);
        entry.seq += 1;
        followed(&hub.followers, topic);
        if let Diffed::Changed(change) = diffed {
            send_change(entry, topic, &change, &hub.clients);
        }
        true
    }

    pub fn set_val(&self, topic: &str, value: Value) {
        let mut hub = self.lock();
        let hub = &mut *hub;
        let Some(entry) = hub.topics.get_mut(topic) else {
            return unknown_topic(topic);
        };
        entry.value = Arc::new(value);
        for id in &entry.subs {
            if let Some(connection) = hub.clients.get(id) {
                connection.out.push_val(topic, Value::clone(&entry.value));
            }
        }
    }

    pub fn emit(&self, channel: &str, ev: &str, data: Value) {
        let mut hub = self.lock();
        let Some(entry) = hub.topics.get(channel) else {
            return unknown_topic(channel);
        };
        let msg = line(&FromCore::Ev {
            channel: channel.into(),
            ev: ev.into(),
            data: Cow::Owned(data),
        });
        if channel == "ui" {
            let active_ui = hub
                .ui
                .filter(|ui| entry.subs.contains(ui))
                .and_then(|ui| hub.clients.get(&ui));
            if let Some(connection) = active_ui {
                connection.out.push(msg);
                return;
            }
            hub.held_ui.push_back(HeldUiEvent {
                at: Instant::now(),
                line: msg,
                name: ev.to_string(),
            });
            drop(hub);
            self.expire_held_later();
            return;
        }
        for id in &entry.subs {
            if let Some(connection) = hub.clients.get(id) {
                connection.out.push(Arc::clone(&msg));
            }
        }
    }

    fn expire_held_later(&self) {
        let shared = self.clone();
        crate::stall::spawn("core", async move {
            tokio::time::sleep(HOLD_UI).await;
            let mut hub = shared.lock();
            while let Some(held) = hub.held_ui.front() {
                if held.at.elapsed() < HOLD_UI {
                    break;
                }
                log::info!(
                    "no ui came within {} s: dropped {}",
                    HOLD_UI.as_secs(),
                    held.name
                );
                hub.held_ui.pop_front();
            }
        });
    }
}

enum Diffed {
    Same,
    Unfollowed,
    Changed(Outgoing),
}

struct ListBase {
    old: Arc<Value>,
    seq: u64,
    followed: bool,
}

pub(super) fn send_change(
    entry: &Topic,
    topic: &str,
    change: &Outgoing,
    clients: &HashMap<ClientId, Client>,
) {
    for id in &entry.subs {
        if let Some(connection) = clients.get(id) {
            connection.out.push_change(topic, change.clone());
        }
    }
}
