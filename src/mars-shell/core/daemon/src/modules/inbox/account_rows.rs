use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::accounts::{KNOWN, KnownApp, SignIn, free_unit, known_app, unit_id};
use super::chats::{self, CONNECTED};
use super::view::Service;
use super::{Ev, Reader, look, markup, workspaces};
use crate::util::{qr, send_if_listening};

pub(super) const ADD_TIMEOUT: Duration = Duration::from_secs(30);
const BINARY: &str = "mars-inbox";
const PAIRING: &str = "pairing";
const PASSWORD: &str = "password";
const SIGN_IN: &str = "sign-in";
const LOGGED_OUT: &str = "logged-out";
const NOT_STARTED_IN_TIME: &str = "It didn't start. Try again.";
const FALLBACK_STEPS: &[&str] = &[
    "Open the app on your phone",
    "Find its linked devices",
    "Point your phone at this code",
];

#[derive(Default)]
pub(super) struct Pending {
    pub adding: HashMap<String, Instant>,
    pub removing: BTreeSet<String>,
    pub failed: BTreeMap<String, String>,
    codes: HashMap<String, (String, Vec<String>)>,
    pub workspaces: workspaces::Choices,
}

impl Pending {
    pub(super) fn next_due(&self) -> Option<Instant> {
        self.adding.values().copied().min()
    }
}

fn linked_by_phone(name: &str) -> bool {
    known_app(name).is_none_or(|app| app.signs_in == SignIn::Phone)
}

fn steps_of(name: &str) -> Vec<String> {
    known_app(name)
        .map_or(FALLBACK_STEPS, |known| known.steps)
        .iter()
        .map(|step| markup::linked(step))
        .collect()
}

fn ask_of(state: &str, code: &str) -> &'static str {
    match state {
        PAIRING if !code.is_empty() => "scan",
        PASSWORD => "password",
        SIGN_IN => "sign_in",
        LOGGED_OUT => "signed_out",
        _ => "",
    }
}

fn binary() -> PathBuf {
    mars_prefix::bin().join(BINARY)
}

impl Reader {
    pub(super) fn follow_accounts(&mut self) {
        let names: BTreeSet<String> = self.daemons.keys().cloned().collect();
        let units: BTreeSet<String> = names.iter().map(|n| unit_id(n)).collect();
        self.pending.adding.retain(|unit, _| !units.contains(unit));
        self.pending.removing.retain(|name| names.contains(name));
        self.pending.codes.retain(|name, (code, _)| {
            self.daemons
                .get(name)
                .is_some_and(|d| d.service.text("PairingCode") == *code)
        });
        let wanted: Vec<(String, String)> = self
            .daemons
            .values()
            .filter(|d| d.service.state() == PAIRING)
            .map(|d| (d.service.name.clone(), d.service.text("PairingCode")))
            .filter(|(name, code)| {
                !code.is_empty() && self.pending.codes.get(name).is_none_or(|(c, _)| c != code)
            })
            .collect();
        for (name, code) in wanted {
            let tx = self.tx.clone();
            self.ctx.spawn(async move {
                let rows = qr::rows(&code).await.unwrap_or_default();
                send_if_listening(&tx, Ev::Qr { name, code, rows });
            });
        }
        self.follow_workspaces();
    }

    pub(super) fn qr_came(&mut self, name: String, code: String, rows: Vec<String>) {
        let current = self
            .daemons
            .get(&name)
            .is_some_and(|d| d.service.text("PairingCode") == code);
        if current {
            self.pending.codes.insert(name, (code, rows));
            self.publish_accounts();
        }
    }

    pub(super) fn account_done(&mut self, id: &str, name: &str, removing: bool, ok: bool) {
        if removing && ok {
            self.forget_account(name);
        }
        if !ok {
            if removing {
                self.pending.removing.remove(name);
                self.pending
                    .failed
                    .insert(name.to_string(), super::accounts::NOT_REMOVED.into());
            } else if self.pending.adding.remove(id).is_some() {
                self.pending
                    .failed
                    .insert(id.to_string(), super::accounts::NOT_STARTED.into());
            }
        }
        self.publish_accounts();
    }

    pub(super) fn accounts_tick(&mut self, now: Instant) {
        let late: Vec<String> = self
            .pending
            .adding
            .extract_if(|_, at| *at <= now)
            .map(|(unit, _)| unit)
            .collect();
        for unit in &late {
            self.pending
                .failed
                .insert(unit.clone(), NOT_STARTED_IN_TIME.into());
        }
        if !late.is_empty() {
            self.publish_accounts();
        }
    }

    pub(super) fn publish_accounts(&self) {
        let services = self.services();
        let state = if binary().exists() {
            let taken: BTreeSet<String> = services.iter().map(|s| unit_id(&s.name)).collect();
            let keys = chats::shortcuts(&services, &self.hidden_in_all);
            let accounts: Vec<Value> = services
                .iter()
                .map(|s| {
                    let mut row = self.account_row(s);
                    row["key"] = keys.get(&s.name).copied().unwrap_or_default().into();
                    row
                })
                .collect();
            json!({"installed": true,
                   "accounts": accounts,
                   "addable": KNOWN.iter()
                       .map(|known| self.addable_row(&free_unit(known.name, &taken), known))
                       .collect::<Vec<_>>()})
        } else {
            json!({"installed": false, "accounts": [], "addable": []})
        };
        self.ctx.state("inbox.accounts", state);
    }

    fn addable_row(&self, unit: &str, known: &KnownApp) -> Value {
        let name = known.name;
        let app = look::app_of(name);
        let why = self.pending.failed.get(unit);
        let adding = self.pending.adding.contains_key(unit);
        let another = self
            .daemons
            .keys()
            .any(|here| look::app_of(here).name == name);
        let sub = match (adding, why) {
            (true, _) => "Starting…",
            (false, Some(why)) => why,
            (false, None) if another => known.add_another,
            (false, None) => known.add_first,
        };
        json!({"unit": unit, "name": name, "glyph": app.glyph, "tint": app.tint, "sub": sub,
               "caution": known.caution, "another": another, "adding": adding, "error": !adding && why.is_some()})
    }

    fn account_row(&self, service: &Service) -> Value {
        let name = &service.name;
        let unit = unit_id(name);
        let app = look::app_of(name);
        let state = service.state();
        let code = service.text("PairingCode");
        let removing = self.pending.removing.contains(name);
        let (dot, word) = if removing {
            ("", "Removing…")
        } else {
            match state.as_str() {
                CONNECTED => ("on", "Connected"),
                PAIRING if code.is_empty() => ("", "Getting a code…"),
                PAIRING => ("attention", "Waiting for a scan"),
                PASSWORD => ("attention", "Needs its password"),
                SIGN_IN => ("attention", "Needs signing in"),
                LOGGED_OUT => ("danger", "Signed out"),
                _ => ("", "Connecting…"),
            }
        };
        let account = service.account();
        let why = self
            .pending
            .failed
            .get(name)
            .or_else(|| self.pending.failed.get(&unit));
        let waiting = service.waits_for_you();
        let sub = match (why, account.is_empty(), state.as_str()) {
            (Some(why), _, _) => why.clone(),
            (None, false, _) => account.clone(),
            (None, true, CONNECTED) => "Linked".into(),
            (None, true, LOGGED_OUT) => "Signed out by your phone".into(),
            (None, true, SIGN_IN) => "Not signed in yet".into(),
            _ => "Not linked yet".into(),
        };
        let trail = if removing {
            ""
        } else if state == CONNECTED || (!account.is_empty() && !waiting && state != LOGGED_OUT) {
            "Remove…"
        } else if (!waiting && state != LOGGED_OUT) || (state == PAIRING && code.is_empty()) {
            "Cancel"
        } else {
            ""
        };
        let (ask, workspaces) = match self.workspace_ask(service) {
            _ if removing => ("", Vec::new()),
            Some(asked) => asked,
            None => (ask_of(&state, &code), Vec::new()),
        };
        let qr = self
            .pending
            .codes
            .get(name)
            .filter(|(known, _)| *known == code)
            .map(|(_, rows)| rows.clone())
            .unwrap_or_default();
        json!({"name": name, "title": service.title_or_app(), "picture": service.picture(), "unit": unit, "glyph": app.glyph,
               "tint": app.tint, "sub": sub, "sub_error": why.is_some(), "dot": dot, "word": word,
               "trail": trail, "linked_by_phone": linked_by_phone(name), "ask": ask, "workspaces": workspaces,
               "state": state, "qr": qr, "steps": steps_of(name),
               "hint": if matches!(state.as_str(), PASSWORD | SIGN_IN) { code } else { String::new() }})
    }
}
