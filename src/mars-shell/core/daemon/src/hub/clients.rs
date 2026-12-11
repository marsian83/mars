use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;

use mars_core_proto::{FromCore, PROTO, Role};
use serde_json::json;
use tokio::sync::watch;

use super::client::{Client, ClientId, remove_client};
use super::held_ui_event::flush_held_ui;
use super::hub_handle::Hub;
use super::inner::{Shown, catalog, close_unfollowed, open_dynamic};
use super::line::line;
use super::outbox::Outbox;
use super::topic::{Topic, snapshot};
use crate::mailbox::{CmdError, Reply};

impl Hub {
    #[must_use]
    pub fn add_client(&self, role: Role) -> (ClientId, Arc<Outbox>) {
        let mut hub = self.lock();
        let id = hub.next_client;
        hub.next_client += 1;
        let out = Outbox::new(id);
        let welcome = FromCore::Welcome {
            proto: PROTO,
            build: hub.build.as_str().into(),
            session: hub.session.as_str().into(),
            profile: hub.profile.name().into(),
            topics: catalog(&hub),
        };
        out.push(line(&welcome));
        hub.clients.insert(
            id,
            Client {
                role,
                out: Arc::clone(&out),
                subs: BTreeSet::new(),
                shown: Vec::new(),
            },
        );
        let old = match role {
            Role::Ui => hub.ui.replace(id),
            Role::Locker => hub.locker.replace(id),
            Role::Ctl => None,
        };
        if let Some(old) = old {
            log::info!("a new {} replaces client {old}", role.as_str());
            remove_client(&mut hub, old, "replaced");
        }
        drop(hub);
        if role != Role::Ctl {
            self.publish_shown();
        }
        (id, out)
    }

    pub fn drop_client(&self, id: ClientId) {
        let mut hub = self.lock();
        let had_surfaces = hub
            .clients
            .get(&id)
            .is_some_and(|connection| connection.role != Role::Ctl);
        remove_client(&mut hub, id, "");
        drop(hub);
        if had_surfaces {
            self.publish_shown();
        }
    }

    pub fn subscribe(&self, client: ClientId, id: Option<String>, topics: &[String]) {
        let mut hub = self.lock();
        let Some(connection) = hub.clients.get(&client) else {
            return;
        };
        let (role, out) = (connection.role, Arc::clone(&connection.out));
        let mut unknown = Vec::new();
        let mut denied = Vec::new();
        let mut opened = Vec::new();
        for name in topics {
            if !hub.topics.contains_key(name) {
                let Some(note) = open_dynamic(&mut hub, name) else {
                    unknown.push(name.clone());
                    continue;
                };
                opened.push(note);
            }
            let entry = hub.topics.get_mut(name).expect("there now");
            if name == "ui" && role != Role::Ui {
                denied.push(name.clone());
                continue;
            }
            entry.add_subscriber(client);
            if let Some(snap) = snapshot(name, entry) {
                out.push_snap(name, snap);
            }
            hub.clients
                .get_mut(&client)
                .expect("checked above")
                .subs
                .insert(name.clone());
            if name == "ui" {
                flush_held_ui(&mut hub, &out);
            }
        }
        for (owner, cmd) in opened {
            if let Some(mailbox) = hub.mailboxes.get(&owner) {
                mailbox.push_internal(cmd);
            }
        }
        let reply = Reply::to(&out, id);
        if let Some(first) = unknown.first() {
            reply.err(
                CmdError::unknown(format!("no topic {first}"))
                    .with_detail(json!({"topic": first, "topics": unknown})),
            );
        } else if !denied.is_empty() {
            reply.err(
                CmdError::denied("only the ui gets ui events".into())
                    .with_detail(json!({"topic": "ui"})),
            );
        } else {
            reply.ok(json!({}));
        }
    }

    pub fn subscribed(&self, topic: &str) -> Option<watch::Receiver<bool>> {
        self.lock().topics.get(topic).map(Topic::watch_subscribed)
    }

    pub fn unsubscribe(&self, client: ClientId, id: Option<String>, topics: &[String]) {
        let mut hub = self.lock();
        let Some(connection) = hub.clients.get_mut(&client) else {
            return;
        };
        let out = Arc::clone(&connection.out);
        for name in topics {
            connection.subs.remove(name);
            out.forget(name);
        }
        for name in topics {
            if let Some(entry) = hub.topics.get_mut(name) {
                entry.remove_subscriber(client);
            }
        }
        close_unfollowed(&mut hub, topics);
        Reply::to(&out, id).ok(json!({}));
    }

    pub fn resync(&self, client: ClientId, topic: &str) {
        let hub = self.lock();
        let Some(connection) = hub.clients.get(&client) else {
            return;
        };
        match hub.topics.get(topic) {
            Some(entry) if entry.subs.contains(&client) => {
                if let Some(snap) = snapshot(topic, entry) {
                    connection.out.push_snap(topic, snap);
                }
            }
            _ => connection.out.push(line(&FromCore::Err {
                id: None,
                code: "unknown".into(),
                msg: format!("not subscribed to {topic}").into(),
                detail: Some(Cow::Owned(json!({"topic": topic}))),
            })),
        }
    }

    pub fn resnap_if_drained(&self, out: &Arc<Outbox>) {
        let hub = self.lock();
        for name in out.take_dirty_if_drained() {
            if let Some(entry) = hub
                .topics
                .get(&name)
                .filter(|entry| entry.subs.contains(&out.id))
                && let Some(snap) = snapshot(&name, entry)
            {
                out.push_snap(&name, snap);
            }
        }
    }

    pub fn set_shown(&self, client: ClientId, surfaces: Vec<String>) {
        if let Some(connection) = self.lock().clients.get_mut(&client) {
            connection.shown = surfaces;
        }
        self.publish_shown();
    }

    #[must_use]
    pub fn shown(&self) -> watch::Receiver<Shown> {
        self.lock().shown.subscribe()
    }

    fn publish_shown(&self) {
        let (set, ui) = {
            let hub = self.lock();
            let mut set = BTreeSet::new();
            for id in [hub.ui, hub.locker].into_iter().flatten() {
                if let Some(connection) = hub.clients.get(&id) {
                    set.extend(connection.shown.iter().cloned());
                }
            }
            let set = Arc::new(set);
            hub.shown.send_if_modified(|old| {
                let changed = **old != *set;
                if changed {
                    *old = Arc::clone(&set);
                }
                changed
            });
            (set, hub.ui.is_some())
        };
        self.set_state("ui.shown", json!({"surfaces": *set, "ui": ui}));
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use mars_core_proto::Kind;

    use super::*;
    use crate::options::{Options, Profile};

    fn hub() -> Hub {
        let opts = Options {
            profile: Profile::Test,
            dir: PathBuf::new(),
            socket: PathBuf::new(),
            front: PathBuf::new(),
            pidfile: PathBuf::new(),
            observe: true,
            allow: BTreeSet::new(),
            modules: None,
            die_with_parent: false,
            stall_check: Duration::ZERO,
        };
        let hub = Hub::new(&opts);
        hub.declare("watched", Kind::State, "test");
        hub
    }

    #[test]
    fn a_topic_is_subscribed_while_any_client_follows_it() {
        let hub = hub();
        let mut subscribed = hub.subscribed("watched").unwrap();
        assert!(!*subscribed.borrow_and_update());
        let (first, _) = hub.add_client(Role::Ctl);
        let (second, _) = hub.add_client(Role::Ctl);
        hub.subscribe(first, None, &["watched".to_string()]);
        hub.subscribe(second, None, &["watched".to_string()]);
        assert!(subscribed.has_changed().unwrap());
        assert!(*subscribed.borrow_and_update());
        hub.unsubscribe(first, None, &["watched".to_string()]);
        assert!(!subscribed.has_changed().unwrap());
        hub.drop_client(second);
        assert!(subscribed.has_changed().unwrap());
        assert!(!*subscribed.borrow_and_update());
    }

    #[tokio::test]
    async fn a_reply_hears_its_caller_leave_even_when_it_already_has() {
        let hub = hub();
        let (client, out) = hub.add_client(Role::Ctl);
        let reply = Reply::to(&out, Some("c1".to_string()));
        let gone = reply.caller_gone();
        let early = tokio::time::timeout(Duration::from_millis(20), reply.caller_gone()).await;
        assert!(early.is_err());
        hub.drop_client(client);
        gone.await;
        reply.caller_gone().await;
    }

    #[test]
    fn an_unknown_topic_has_nothing_to_watch() {
        assert!(hub().subscribed("nothing").is_none());
    }
}
