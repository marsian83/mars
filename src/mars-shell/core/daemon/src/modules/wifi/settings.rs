use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task::{self, JoinError, JoinSet};
use tokio::time;
use tokio::time::Instant;

use super::Watcher;
use super::join_code::join_code_text;
use super::root_half::{Change, NetworkSettings, RootHalf, SavedNetwork, TakesEffect, Unread};
use super::view::{self, Known, Read};
use crate::args;
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::util::qr;

pub(super) const FAMILY: &str = "wifi.settings/*";
const BUSY: &str = "busy";
const FAILED: &str = "failed";
const INTERNAL: &str = "internal";
const NOT_SAVED: &str = "That network isn't saved any more.";
const READ_AGAIN_AFTER: Duration = Duration::from_secs(2);

type SettingsRead = Result<NetworkSettings, Unread>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Generation(u64);

impl Generation {
    #[must_use]
    fn next(self) -> Generation {
        Generation(self.0 + 1)
    }
}

#[derive(Debug)]
enum Page {
    NotSaved,
    Read(SettingsRead),
}

pub(super) struct Heard {
    known: String,
    generation: Generation,
    read: SettingsRead,
}

pub(super) struct Changed {
    known: String,
    effect: TakesEffect,
    outcome: Result<(), CmdError>,
    after: SettingsRead,
    reply: Reply,
}

pub(super) struct SettingsPages {
    root: Arc<RootHalf>,
    shown: BTreeMap<String, String>,
    pages: BTreeMap<String, Page>,
    generations: BTreeMap<String, Generation>,
    pub(super) reads: JoinSet<Heard>,
    pub(super) changes: JoinSet<Changed>,
    pub(super) reveals: JoinSet<()>,
}

impl SettingsPages {
    #[must_use]
    pub(super) fn new() -> SettingsPages {
        SettingsPages {
            root: Arc::new(RootHalf::of_system()),
            shown: BTreeMap::new(),
            pages: BTreeMap::new(),
            generations: BTreeMap::new(),
            reads: JoinSet::new(),
            changes: JoinSet::new(),
            reveals: JoinSet::new(),
        }
    }

    fn is_shown(&self, known: &str) -> bool {
        self.shown.values().any(|shown| shown == known)
    }

    fn generation(&self, known: &str) -> Generation {
        self.generations.get(known).copied().unwrap_or_default()
    }

    fn keep(&mut self, known: &str, page: Page) -> bool {
        if !self.is_shown(known) {
            return false;
        }
        self.pages.insert(known.to_owned(), page);
        true
    }

    fn heard(&mut self, heard: Heard) -> Option<String> {
        let Heard {
            known,
            generation,
            read,
        } = heard;
        if generation != self.generation(&known) {
            return None;
        }
        log_unread(&read);
        self.keep(&known, Page::Read(read)).then_some(known)
    }

    fn change_landed(&mut self, known: &str, after: SettingsRead) -> bool {
        let generation = self.generation(known).next();
        self.generations.insert(known.to_owned(), generation);
        log_unread(&after);
        self.keep(known, Page::Read(after))
    }

    fn unread(&self) -> BTreeSet<String> {
        self.shown
            .values()
            .filter(|known| !self.pages.contains_key(*known))
            .cloned()
            .collect()
    }

    fn saved_again(&mut self, saved: &[Known]) -> Vec<String> {
        let back: Vec<String> = self
            .pages
            .iter()
            .filter(|(known, page)| {
                matches!(page, Page::NotSaved) && saved_network_in(saved, known).is_some()
            })
            .map(|(known, _)| known.clone())
            .collect();
        for known in &back {
            self.pages.remove(known);
        }
        back
    }
}

fn saved_network_in(saved: &[Known], known: &str) -> Option<SavedNetwork> {
    saved
        .iter()
        .find(|k| k.path == known)
        .map(|k| SavedNetwork::of(&k.name, &k.kind))
}

fn log_unread(read: &SettingsRead) {
    if let Err(unread) = read
        && unread.error().code == FAILED
    {
        log::info!("wifi: a network's settings: {}", unread.error().msg);
    }
}

fn joined_known(s: &Read) -> Option<&str> {
    if !view::joined_states(&s.state) {
        return None;
    }
    let connected = s.connected.as_deref()?;
    let network = s.networks.iter().find(|n| n.path == connected)?;
    network.known.as_deref()
}

fn not_saved() -> CmdError {
    CmdError::not_found(NOT_SAVED.into())
}

fn internal(error: &JoinError) -> CmdError {
    CmdError::new(INTERNAL, error.to_string())
}

#[must_use]
fn settings_topic(page: Option<&Page>) -> Value {
    let unread = NetworkSettings::default();
    let (ready, configurable, settings) = match page {
        None => (false, false, &unread),
        Some(Page::Read(Ok(settings))) => (true, true, settings),
        Some(Page::NotSaved | Page::Read(Err(_))) => (true, false, &unread),
    };
    let mut topic = json!(settings);
    topic["ready"] = ready.into();
    topic["configurable"] = configurable.into();
    topic
}

async fn read_once(root: Arc<RootHalf>, network: SavedNetwork) -> SettingsRead {
    task::spawn_blocking(move || root.settings(&network))
        .await
        .unwrap_or_else(|error| Err(Unread::ForGood(internal(&error))))
}

async fn settings_read(root: Arc<RootHalf>, network: SavedNetwork) -> SettingsRead {
    let first = read_once(Arc::clone(&root), network.clone()).await;
    if !matches!(first, Err(Unread::ForNow(_))) {
        return first;
    }
    time::sleep(READ_AGAIN_AFTER).await;
    read_once(root, network).await
}

async fn changed_on(
    root: Arc<RootHalf>,
    network: SavedNetwork,
    change: Change,
) -> Result<(), CmdError> {
    task::spawn_blocking(move || root.change(&network, &change))
        .await
        .unwrap_or_else(|error| Err(internal(&error)))
}

async fn revealed(root: Arc<RootHalf>, network: SavedNetwork) -> Result<Value, CmdError> {
    let name = network.name().to_owned();
    let password = task::spawn_blocking(move || root.password(&network))
        .await
        .map_err(|error| internal(&error))??;
    let rows = qr::rows(&join_code_text(&name, &password))
        .await
        .unwrap_or_else(|| {
            log::info!("wifi: the saved password's QR code wasn't made");
            Vec::new()
        });
    Ok(json!({"password": password, "qr": rows}))
}

impl Watcher {
    pub(super) fn settings_opened(&mut self, args: &Value) {
        let (Some(topic), Some(known)) = (args["topic"].as_str(), args["args"][0].as_str()) else {
            return;
        };
        self.settings
            .shown
            .insert(topic.to_owned(), known.to_owned());
        self.publish_settings(known);
        self.read_settings(known.to_owned());
    }

    pub(super) fn settings_closed(&mut self, args: &Value) {
        let Some(topic) = args["topic"].as_str() else {
            return;
        };
        let Some(known) = self.settings.shown.remove(topic) else {
            return;
        };
        if !self.settings.is_shown(&known) {
            self.settings.pages.remove(&known);
        }
    }

    fn saved_network(&self, known: &str) -> Option<SavedNetwork> {
        let s = view::read(self.objs.as_ref(), &self.signals);
        saved_network_in(&s.known, known)
    }

    fn read_settings(&mut self, known: String) {
        let Some(network) = self.saved_network(&known) else {
            if self.settings.keep(&known, Page::NotSaved) {
                self.publish_settings(&known);
            }
            return;
        };
        let root = Arc::clone(&self.settings.root);
        let generation = self.settings.generation(&known);
        self.settings.reads.spawn(async move {
            Heard {
                read: settings_read(root, network).await,
                known,
                generation,
            }
        });
    }

    pub(super) fn read_saved_again(&mut self) {
        let any_not_saved = self
            .settings
            .pages
            .values()
            .any(|page| matches!(page, Page::NotSaved));
        if !any_not_saved {
            return;
        }
        let s = view::read(self.objs.as_ref(), &self.signals);
        for known in self.settings.saved_again(&s.known) {
            self.publish_settings(&known);
            self.read_settings(known);
        }
    }

    fn read_unread(&mut self) {
        for known in self.settings.unread() {
            self.read_settings(known);
        }
    }

    fn settings_task_stopped(&mut self, task: &str, error: &JoinError) {
        log::warn!("wifi: {task} a network's settings stopped: {error}");
        self.read_unread();
    }

    pub(super) fn settings_heard(&mut self, heard: Result<Heard, JoinError>) {
        let heard = match heard {
            Ok(heard) => heard,
            Err(error) => return self.settings_task_stopped("reading", &error),
        };
        if let Some(known) = self.settings.heard(heard) {
            self.publish_settings(&known);
        }
    }

    fn publish_settings(&self, known: &str) {
        let value = settings_topic(self.settings.pages.get(known));
        for (topic, shown) in &self.settings.shown {
            if shown == known {
                self.ctx.state(topic, value.clone());
            }
        }
    }

    pub(super) fn change_settings(
        &mut self,
        cmd: Cmd,
        change_of: fn(&Value) -> Result<Change, CmdError>,
    ) {
        let asked = args::text(&cmd.args, "known").and_then(|known| {
            let change = change_of(&cmd.args)?;
            if !self.settings.changes.is_empty() {
                return Err(CmdError::new(BUSY, "Still saving the last change.".into()));
            }
            let network = self.saved_network(known).ok_or_else(not_saved)?;
            Ok((known.to_owned(), network, change))
        });
        let (known, network, change) = match asked {
            Ok(asked) => asked,
            Err(error) => return cmd.reply.err(error),
        };
        let root = Arc::clone(&self.settings.root);
        let reply = cmd.reply;
        self.settings.changes.spawn(async move {
            let effect = change.takes_effect();
            let outcome = changed_on(Arc::clone(&root), network.clone(), change).await;
            Changed {
                effect,
                outcome,
                after: settings_read(root, network).await,
                known,
                reply,
            }
        });
    }

    pub(super) async fn settings_changed(&mut self, done: Result<Changed, JoinError>) {
        let changed = match done {
            Ok(changed) => changed,
            Err(error) => return self.settings_task_stopped("changing", &error),
        };
        let Changed {
            known,
            effect,
            outcome,
            after,
            reply,
        } = changed;
        let took = outcome.is_ok();
        if self.settings.change_landed(&known, after) {
            self.publish_settings(&known);
        }
        reply.send(outcome.map(|()| json!({})));
        let s = view::read(self.objs.as_ref(), &self.signals);
        if !took || joined_known(&s) != Some(known.as_str()) {
            return;
        }
        match effect {
            TakesEffect::AtNextJoin => {
                self.rejoin(&s);
                self.publish().await;
            }
            TakesEffect::OnTheLink => self.addresses.changed(Instant::now()),
        }
    }

    pub(super) fn reveal_password(&mut self, cmd: Cmd) {
        let network = args::text(&cmd.args, "known").and_then(|known| {
            if !self.settings.reveals.is_empty() {
                return Err(CmdError::new(
                    BUSY,
                    "Still asking for the last password.".into(),
                ));
            }
            self.saved_network(known).ok_or_else(not_saved)
        });
        let network = match network {
            Ok(network) => network,
            Err(error) => return cmd.reply.err(error),
        };
        let root = Arc::clone(&self.settings.root);
        let reply = cmd.reply;
        self.settings
            .reveals
            .spawn(async move { reply.send(revealed(root, network).await) });
    }
}

pub(super) fn password_revealed(done: Result<(), JoinError>) {
    if let Err(error) = done {
        log::warn!("wifi: showing a saved password stopped: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_topic_carries_the_settings_and_how_many_servers_fit() {
        let settings: NetworkSettings = serde_json::from_value(json!({
            "saved": true, "private": false, "has_password": true, "managed": true,
            "ip": {"manual": true, "address": "192.168.1.50", "mask": "255.255.255.0",
                   "router": "192.168.1.1"},
            "dns": {"manual": false, "servers": [], "max": 4},
        }))
        .unwrap();
        assert_eq!(
            settings_topic(Some(&Page::Read(Ok(settings)))),
            json!({
                "ready": true, "configurable": true, "private": false, "has_password": true,
                "managed": true,
                "ip": {"manual": true, "address": "192.168.1.50", "mask": "255.255.255.0",
                       "router": "192.168.1.1"},
                "dns": {"manual": false, "servers": [], "max": 4},
            })
        );
    }

    #[test]
    fn an_unread_network_is_ready_but_not_configurable() {
        let denied = Page::Read(Err(Unread::ForGood(CmdError::denied("not allowed".into()))));
        let topic = settings_topic(Some(&denied));
        assert_eq!(topic["ready"], json!(true));
        assert_eq!(topic["configurable"], json!(false));
        assert_eq!(topic["dns"]["max"], json!(0));
        assert_eq!(settings_topic(None)["ready"], json!(false));
    }

    const HOME: &str = "/net/connman/iwd/home_psk";
    const TOPIC: &str = "wifi.settings/home";

    fn private(on: bool) -> NetworkSettings {
        serde_json::from_value(json!({
            "private": on, "has_password": true, "managed": true,
            "ip": {"manual": false, "address": "", "mask": "", "router": ""},
            "dns": {"manual": false, "servers": [], "max": 4},
        }))
        .unwrap()
    }

    fn home_shown() -> SettingsPages {
        let mut pages = SettingsPages::new();
        pages.shown.insert(TOPIC.into(), HOME.into());
        pages
    }

    fn shown_private(pages: &SettingsPages) -> Value {
        settings_topic(pages.pages.get(HOME))["private"].clone()
    }

    fn home_saved() -> Known {
        Known {
            path: HOME.into(),
            name: "Home".into(),
            kind: "psk".into(),
            hidden: false,
            auto: true,
            last: None,
        }
    }

    #[test]
    fn a_read_begun_before_a_change_landed_never_overwrites_it() {
        let mut pages = home_shown();
        let before = pages.generation(HOME);
        assert!(pages.change_landed(HOME, Ok(private(true))));
        let stale = Heard {
            known: HOME.into(),
            generation: before,
            read: Ok(private(false)),
        };
        assert_eq!(pages.heard(stale), None);
        assert_eq!(shown_private(&pages), json!(true));
        let fresh = Heard {
            known: HOME.into(),
            generation: pages.generation(HOME),
            read: Ok(private(false)),
        };
        assert_eq!(pages.heard(fresh).as_deref(), Some(HOME));
        assert_eq!(shown_private(&pages), json!(false));
    }

    #[test]
    fn a_read_of_a_closed_page_is_not_kept() {
        let mut pages = SettingsPages::new();
        let heard = Heard {
            known: HOME.into(),
            generation: pages.generation(HOME),
            read: Ok(private(true)),
        };
        assert_eq!(pages.heard(heard), None);
        assert!(pages.pages.is_empty());
    }

    #[test]
    fn a_page_opened_before_iwd_listed_the_network_is_read_once_it_does() {
        let mut pages = home_shown();
        assert!(pages.keep(HOME, Page::NotSaved));
        assert_eq!(settings_topic(pages.pages.get(HOME))["ready"], json!(true));
        assert!(pages.saved_again(&[]).is_empty());
        let back = pages.saved_again(&[home_saved()]);
        assert_eq!(back, vec![HOME.to_owned()]);
        assert_eq!(settings_topic(pages.pages.get(HOME))["ready"], json!(false));
        assert!(pages.saved_again(&[home_saved()]).is_empty());
    }

    #[test]
    fn a_page_that_was_read_is_not_read_again_when_iwd_changes() {
        let mut pages = home_shown();
        assert!(pages.keep(HOME, Page::Read(Ok(private(true)))));
        assert!(pages.saved_again(&[home_saved()]).is_empty());
        assert!(pages.unread().is_empty());
    }
}
