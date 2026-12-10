use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use mars_core_proto::{Kind, TopicInfo};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::client::{Client, ClientId};
use super::follower::{FollowedTopics, followed};
use super::held_ui_event::HeldUiEvent;
use super::prompts;
use super::topic::{Topic, snapshot};
use crate::mailbox::{Caller, Cmd, Mailbox, Reply};
use crate::options::Profile;

pub type Shown = Arc<BTreeSet<String>>;

pub(super) struct Inner {
    pub(super) session: String,
    pub(super) profile: Profile,
    pub(super) build: String,
    pub(super) topics: BTreeMap<String, Topic>,
    pub(super) families: BTreeMap<String, (Kind, String)>,
    pub(super) clients: HashMap<ClientId, Client>,
    pub(super) next_client: ClientId,
    pub(super) ui: Option<ClientId>,
    pub(super) locker: Option<ClientId>,
    pub(super) mailboxes: HashMap<String, Arc<Mailbox>>,
    pub(super) modules: Vec<Value>,
    pub(super) held_ui: VecDeque<HeldUiEvent>,
    pub(super) shown: watch::Sender<Shown>,
    pub(super) prompts: prompts::Prompts,
    pub(super) followers: Vec<FollowedTopics>,
}

pub(super) fn catalog(hub: &Inner) -> Vec<TopicInfo> {
    let mut out: Vec<TopicInfo> = hub
        .topics
        .iter()
        .filter(|(_, entry)| !entry.dynamic)
        .map(|(name, entry)| TopicInfo {
            name: name.clone(),
            kind: entry.kind,
        })
        .collect();
    out.extend(hub.families.iter().map(|(name, (kind, _))| TopicInfo {
        name: format!("{name}/*"),
        kind: *kind,
    }));
    out.sort_by(|left, right| left.name.cmp(&right.name));
    out
}

pub(super) fn open_dynamic(hub: &mut Inner, name: &str) -> Option<(String, Cmd)> {
    let (family, args) = mars_core_proto::topic::split(name)?;
    let (kind, owner) = hub.families.get(family)?.clone();
    hub.topics
        .insert(name.to_string(), Topic::new(kind, &owner, false, true));
    Some((owner, open_note(name, &args)))
}

pub(super) fn open_note(name: &str, args: &[String]) -> Cmd {
    Cmd {
        verb: "topic.open".into(),
        args: json!({"topic": name, "args": args}),
        from: Caller {
            client: 0,
            role: None,
        },
        reply: Reply::none(),
    }
}

pub(super) fn close_unfollowed(hub: &mut Inner, names: &[String]) {
    for name in names {
        let Some(entry) = hub.topics.get(name) else {
            continue;
        };
        if !entry.dynamic || !entry.subs.is_empty() {
            continue;
        }
        let owner = entry.owner.clone();
        hub.topics.remove(name);
        if let Some(mailbox) = hub.mailboxes.get(&owner) {
            mailbox.push_internal(Cmd {
                verb: "topic.close".into(),
                args: json!({"topic": name}),
                from: Caller {
                    client: 0,
                    role: None,
                },
                reply: Reply::none(),
            });
        }
    }
}

pub(super) fn first_publish(hub: &mut Inner, topic: &str) {
    followed(&hub.followers, topic);
    let Some(entry) = hub.topics.get_mut(topic) else {
        return;
    };
    entry.published = true;
    entry.seq += 1;
    if let Some(snap) = snapshot(topic, entry) {
        for id in &entry.subs {
            if let Some(connection) = hub.clients.get(id) {
                connection.out.push_snap(topic, snap.clone());
            }
        }
    }
}
