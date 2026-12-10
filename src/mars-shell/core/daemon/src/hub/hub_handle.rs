use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use mars_core_proto::{Kind, PROTO};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::sync::watch;

use super::build_id::build_id;
use super::follower::{FollowedTopics, Follower};
use super::inner::{Inner, Shown};
use super::prompts;
use super::topic::Topic;
use crate::mailbox::Mailbox;
use crate::options::{Options, Profile};

#[derive(Clone)]
pub struct Hub(pub(super) Arc<Mutex<Inner>>);

impl Hub {
    #[must_use]
    pub fn new(opts: &Options) -> Hub {
        Hub(Arc::new(Mutex::new(Inner {
            session: crate::util::random_hex(),
            profile: opts.profile,
            build: build_id().to_string(),
            topics: BTreeMap::new(),
            families: BTreeMap::new(),
            clients: HashMap::new(),
            next_client: 1,
            ui: None,
            locker: None,
            mailboxes: HashMap::new(),
            modules: Vec::new(),
            held_ui: VecDeque::new(),
            shown: watch::channel(Shown::default()).0,
            prompts: prompts::Prompts::default(),
            followers: Vec::new(),
        })))
    }

    #[must_use]
    pub fn profile(&self) -> Profile {
        self.lock().profile
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, Inner> {
        crate::util::held_or_restart(&self.0, "the hub")
    }

    pub(super) fn declare(&self, name: &str, kind: Kind, owner: &str) {
        let mut hub = self.lock();
        if let Some(family) = name.strip_suffix("/*") {
            hub.families
                .insert(family.to_string(), (kind, owner.to_string()));
            return;
        }
        hub.topics.insert(
            name.to_string(),
            Topic::new(kind, owner, owner == "core", false),
        );
    }

    pub fn declare_core_topics(&self) {
        for (name, kind) in [
            ("core.info", Kind::State),
            ("core.modules", Kind::List),
            ("core.front", Kind::Events),
            ("prompts", Kind::List),
            ("ui", Kind::Events),
            ("ui.prefs", Kind::State),
            ("ui.shown", Kind::State),
        ] {
            self.declare(name, kind, "core");
        }
        let (profile, build) = {
            let hub = self.lock();
            (hub.profile.name(), hub.build.clone())
        };
        self.set_state(
            "core.info",
            json!({"proto": PROTO, "build": build, "profile": profile, "started": crate::util::now_ms()}),
        );
        self.set_state("ui.shown", json!({"surfaces": [], "ui": false}));
    }

    #[must_use]
    pub fn mailbox(&self, module: &str) -> Option<Arc<Mailbox>> {
        self.lock().mailboxes.get(module).cloned()
    }

    #[must_use]
    pub fn get(&self, topic: &str) -> Option<Value> {
        self.lock()
            .topics
            .get(topic)
            .map(|entry| Value::clone(&entry.value))
    }

    #[must_use]
    pub fn published(&self, topic: &str) -> Option<Value> {
        self.lock()
            .topics
            .get(topic)
            .filter(|entry| entry.published)
            .map(|entry| Value::clone(&entry.value))
    }

    #[must_use]
    pub fn follow(&self, topics: &[&str]) -> Follower {
        let (changes, receiver) = mpsc::unbounded_channel();
        let mut hub = self.lock();
        hub.followers
            .retain(|follower| !follower.changes.is_closed());
        hub.followers.push(FollowedTopics {
            names: topics.iter().map(ToString::to_string).collect(),
            changes,
        });
        Follower { changes: receiver }
    }
}
