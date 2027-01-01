use std::future;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::listening::Listener;
use super::page;
use super::root_half::{self, AlwaysPublic, FirewallState, Network, Row, Step};
use super::words;
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::util::inotify::{self, Inotify};
use crate::util::offered_record::OfferedRecord;
use crate::util::xdg;

pub(super) const ANSWERED: &str = "firewall.note_answered";
const RECORD: &str = "mars/firewall-networks-asked";
const JOINED_SETTLES_WITHIN: Duration = Duration::from_secs(3);
const KEY: &str = "mars-firewall-network";
const APP: &str = "Settings";
const ICON: &str = "com.marslinux.settings";
const PAGE: &str = "firewall";
const BODY_CLICK: &str = "default";
const TRUST: &str = "trust ";
const ALWAYS_ALLOW: &str = "allow ";

pub(super) struct Joining {
    links: Option<Inotify>,
    due: Option<Instant>,
    asked: OfferedRecord,
    shown_for: Option<String>,
}

pub(super) enum Answer {
    OpenPage,
    Change(Vec<Step>),
}

#[derive(Debug, PartialEq, Eq)]
struct Question {
    network: String,
    network_title: String,
    closed: Vec<Closed>,
}

#[derive(Debug, PartialEq, Eq)]
struct Closed {
    row: String,
    title: String,
}

impl Joining {
    #[must_use]
    pub(super) fn watching(links: &Path) -> Joining {
        let watch = Inotify::new()
            .and_then(|events| events.add(links, inotify::dir_changes()).map(|_| events))
            .inspect_err(|error| {
                log::info!("firewall: not asking about new networks: {error}");
            })
            .ok();
        Joining {
            due: watch
                .is_some()
                .then(|| Instant::now() + JOINED_SETTLES_WITHIN),
            links: watch,
            asked: OfferedRecord::at(xdg::state().join(RECORD)),
            shown_for: None,
        }
    }

    #[must_use]
    pub(super) fn due(&self) -> Option<Instant> {
        self.due
    }

    pub(super) fn looked(&mut self) {
        self.due = self.due.filter(|due| *due > Instant::now());
    }

    pub(super) async fn changed(&self) -> io::Result<()> {
        match &self.links {
            Some(links) => links.events().await.map(|_| ()),
            None => future::pending().await,
        }
    }

    pub(super) fn note_change(&mut self, changed: io::Result<()>) {
        match changed {
            Ok(()) => self.due = Some(Instant::now() + JOINED_SETTLES_WITHIN),
            Err(error) => {
                log::warn!("firewall: following the networks: {error}");
                self.links = None;
            }
        }
    }

    pub(super) fn withdraw_if_settled(&mut self, hub: &Hub, state: &FirewallState) {
        let Some(network) = &self.shown_for else {
            return;
        };
        let still_asked = state.on
            && state
                .networks
                .iter()
                .any(|one| one.id == *network && one.current && !one.trusted);
        if !still_asked {
            self.shown_for = None;
            hub.tell("notify", "notify.withdraw", json!({ "key": KEY }));
        }
    }

    pub(super) fn ask_if_new(&mut self, hub: &Hub, state: &FirewallState, listeners: &[Listener]) {
        let asked = match self.asked.read() {
            Ok(asked) => asked,
            Err(error) => return log::warn!("firewall: {error}"),
        };
        let was_asked =
            |network: &str| asked.contains(network) || self.shown_for.as_deref() == Some(network);
        let Some(question) = question(state, listeners, was_asked) else {
            return;
        };
        if !hub.tell("notify", "notify.post", note(&question)) {
            return log::info!("firewall: no notifications here to ask about a new network");
        }
        self.shown_for = Some(question.network.clone());
        if let Err(error) = self.asked.remember(&asked, &[question.network].into()) {
            log::warn!("firewall: {}: {error}", self.asked.path().display());
        }
    }
}

pub(super) fn open_page(hub: &Hub) {
    hub.tell("settings", "settings.open", json!({ "page": PAGE }));
}

pub(super) fn answer(args: &Value) -> Result<Answer, CmdError> {
    let key = args.get("key").and_then(Value::as_str).unwrap_or_default();
    if key == BODY_CLICK {
        return Ok(Answer::OpenPage);
    }
    if let Some(network) = key.strip_prefix(TRUST) {
        return root_half::trust(network).map(Answer::Change);
    }
    if let Some(row) = key.strip_prefix(ALWAYS_ALLOW) {
        return root_half::open_everywhere(row).map(Answer::Change);
    }
    Err(CmdError::bad_request(
        "key: default, trust NETWORK or allow ROW".into(),
    ))
}

fn question(
    state: &FirewallState,
    listeners: &[Listener],
    was_asked: impl Fn(&str) -> bool,
) -> Option<Question> {
    if !state.on || state.blocked || !state.decided {
        return None;
    }
    let is_new = |network: &&Network| {
        network.current
            && !network.trusted
            && network.locked == AlwaysPublic::No
            && !was_asked(&network.id)
    };
    let network = state.networks.iter().find(is_new)?;
    let is_closed_here =
        |row: &&Row| row.trusted && !row.public && page::is_running(row, listeners);
    let closed: Vec<Closed> = state
        .rows
        .iter()
        .filter(is_closed_here)
        .map(|row| Closed {
            row: row.id.clone(),
            title: words::row_title(row),
        })
        .collect();
    (!closed.is_empty()).then(|| Question {
        network: network.id.clone(),
        network_title: words::network_title(network),
        closed,
    })
}

fn note(question: &Question) -> Value {
    let titles: Vec<String> = question
        .closed
        .iter()
        .map(|closed| closed.title.clone())
        .collect();
    let mut actions = vec![
        json!([BODY_CLICK, "Open Settings"]),
        json!([format!("{TRUST}{}", question.network), "Trust This Network"]),
    ];
    let verb = match question.closed.as_slice() {
        [only] => {
            actions.push(json!([
                format!("{ALWAYS_ALLOW}{}", only.row),
                format!("Always Allow {}", only.title)
            ]));
            "is"
        }
        _ => "are",
    };
    json!({
        "app": APP,
        "summary": format!("{} is a new network", question.network_title),
        "body": format!("{} {verb} closed here until you trust it.", words::listed(&titles)),
        "icon": ICON,
        "key": KEY,
        "actions": actions,
        "answer_to": ANSWERED,
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::*;
    use crate::hub::hub_declaring;

    const CAFE: &str = "wifi:psk:43616665";

    fn state(changes: &Value) -> FirewallState {
        let mut state = json!({
            "on": true, "blocked": false, "decided": true,
            "rows": [
                {"id": "Mars Link", "kind": "app", "name": "Mars Link", "ports": ["41000:41255/tcp"],
                 "from": [], "place": "", "trusted": true, "public": true, "default_public": true},
                {"id": "LocalSend", "kind": "app", "name": "LocalSend", "ports": ["53317/tcp"],
                 "from": [], "place": "", "trusted": true, "public": false, "default_public": false},
                {"id": "SSH", "kind": "app", "name": "SSH server", "ports": ["22/tcp"],
                 "from": [], "place": "", "trusted": true, "public": false, "default_public": false},
            ],
            "networks": [{"id": CAFE, "kind": "wifi", "name": "Cafe", "router": "",
                          "current": true, "locked": "", "trusted": false}],
        });
        for (key, value) in changes.as_object().unwrap() {
            state[key] = value.clone();
        }
        serde_json::from_value(state).unwrap()
    }

    fn cafe(changes: &Value) -> Value {
        let mut network = json!({"id": CAFE, "kind": "wifi", "name": "Cafe", "router": "",
                                 "current": true, "locked": "", "trusted": false});
        for (key, value) in changes.as_object().unwrap() {
            network[key] = value.clone();
        }
        json!({ "networks": [network] })
    }

    fn waiting_on(ports: &[u16]) -> Vec<Listener> {
        ports.iter().copied().map(Listener::unnamed).collect()
    }

    #[test]
    fn one_app_closed_here_can_be_allowed_from_the_note() {
        let question = question(&state(&json!({})), &waiting_on(&[53317]), |_| false).unwrap();
        let note = note(&question);

        assert_eq!(note["summary"], "Cafe is a new network");
        assert_eq!(note["body"], "LocalSend is closed here until you trust it.");
        assert_eq!(
            note["actions"],
            json!([
                ["default", "Open Settings"],
                [format!("trust {CAFE}"), "Trust This Network"],
                ["allow LocalSend", "Always Allow LocalSend"]
            ])
        );
    }

    #[test]
    fn several_closed_here_can_only_be_trusted_from_the_note() {
        let question = question(&state(&json!({})), &waiting_on(&[53317, 22]), |_| false).unwrap();
        let note = note(&question);

        assert_eq!(
            note["body"],
            "LocalSend and SSH server are closed here until you trust it."
        );
        assert_eq!(note["actions"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn nothing_is_asked_when_nothing_running_is_closed_or_the_answer_is_known() {
        let asks = |changes: &Value, ports: &[u16], was_asked: bool| {
            question(&state(changes), &waiting_on(ports), |_| was_asked).is_some()
        };
        assert!(asks(&json!({}), &[53317], false));
        assert!(!asks(&json!({}), &[41000], false));
        assert!(!asks(&json!({}), &[], false));
        assert!(!asks(&json!({}), &[53317], true));
        for changes in [
            json!({"on": false}),
            json!({"blocked": true}),
            json!({"decided": false}),
            cafe(&json!({"trusted": true})),
            cafe(&json!({"current": false})),
            cafe(&json!({"locked": "open"})),
        ] {
            assert!(!asks(&changes, &[53317], false), "{changes}");
        }
    }

    fn never_asked(test: &str) -> Joining {
        let folder = env::temp_dir().join(format!("mars-core-joining-{}-{test}", process::id()));
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        Joining {
            links: None,
            due: None,
            asked: OfferedRecord::at(folder.join("asked")),
            shown_for: None,
        }
    }

    #[test]
    fn a_network_joined_before_notify_runs_is_asked_about_once() {
        let (hub, notify) = hub_declaring("notify");
        let mut joining = never_asked("early");
        joining.ask_if_new(&hub, &state(&json!({})), &waiting_on(&[53317]));
        joining.ask_if_new(&hub, &state(&json!({})), &waiting_on(&[53317]));

        let told = notify.drain();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].args["key"], KEY);
        assert!(joining.asked.read().unwrap().contains(CAFE));
    }

    #[test]
    fn a_question_notify_did_not_take_is_asked_again() {
        let (hub, notify) = hub_declaring("notify");
        let mut joining = never_asked("away");
        notify.close();
        joining.ask_if_new(&hub, &state(&json!({})), &waiting_on(&[53317]));
        assert!(joining.asked.read().unwrap().is_empty());

        notify.open();
        joining.ask_if_new(&hub, &state(&json!({})), &waiting_on(&[53317]));
        assert_eq!(notify.drain().len(), 1);
    }

    #[test]
    fn the_answer_names_what_to_change() {
        assert!(matches!(
            answer(&json!({"key": "default"})),
            Ok(Answer::OpenPage)
        ));
        for key in [format!("trust {CAFE}"), "allow LocalSend".to_string()] {
            assert!(matches!(
                answer(&json!({ "key": key })),
                Ok(Answer::Change(_))
            ));
        }
        assert!(answer(&json!({"key": "other"})).is_err());
        assert!(answer(&json!({})).is_err());
    }
}
