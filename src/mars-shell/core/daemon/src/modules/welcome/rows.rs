use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::args;
use crate::hub::Hub;
use crate::modules::input::CopilotKey;

pub(super) const SECURE_BOOT: &str = "secureboot";
const GITHUB_ACCOUNT: &str = "github.account";
const DICTATION_SETUP: &str = "dictate.setup";
const LINK: &str = "link";
const FINGERPRINT_READER: &str = "fingerprint.reader";
const FINGERPRINT: &str = "fingerprint";
pub(super) const TOPICS: [&str; 6] = [
    SECURE_BOOT,
    GITHUB_ACCOUNT,
    DICTATION_SETUP,
    LINK,
    FINGERPRINT_READER,
    FINGERPRINT,
];
const DICTATION_READY: &str = "ready";
const DICTATION_INSTALLING: &str = "installing";
const DICTATION_OFF: &str = "off";
const DICTATION_FAILED: &str = "failed";
const DICTATION_READY_DETAIL: &str = "Ready. Hold the Copilot key and talk.";
const SECURE_BOOT_ON: &str = "on";
const SUPPORTED_READER: &str = "supported";
const FAILED_ENROL: &str = "failed";
const SETUP_NETWORK_UP: [&str; 2] = ["starting", "on"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum RowId {
    SecureBoot,
    GitHub,
    Dictation,
    Phone,
    Fingerprint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum RowState {
    Todo,
    Busy,
    Done,
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Now {
    Todo,
    Busy,
    Done { detail: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) id: RowId,
    pub(super) now: Now,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Row {
    pub(super) id: RowId,
    pub(super) state: RowState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) detail: Option<String>,
}

#[must_use]
pub(super) fn found_in(hub: &Hub, copilot_key: Option<&CopilotKey>) -> Vec<Found> {
    let secure_boot = secure_boot_found(hub.get(SECURE_BOOT).as_ref());
    let github = github_found(hub.get(GITHUB_ACCOUNT).as_ref());
    let dictation = dictation_found(hub.get(DICTATION_SETUP).as_ref(), copilot_key);
    let others = found(
        hub.get(LINK).as_ref(),
        hub.get(FINGERPRINT_READER).as_ref(),
        hub.get(FINGERPRINT).as_ref(),
    );
    secure_boot
        .into_iter()
        .chain(github)
        .chain(dictation)
        .chain(others)
        .collect()
}

#[must_use]
pub(super) fn secure_boot_found(told: Option<&Value>) -> Option<Found> {
    let told = told?;
    if told.get("applies").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let state = args::lenient_text(told, "state")?;
    let now = if told.get("enrolling").and_then(Value::as_bool) == Some(true) {
        Now::Busy
    } else if state == SECURE_BOOT_ON {
        Now::Done { detail: None }
    } else {
        Now::Todo
    };
    Some(Found {
        id: RowId::SecureBoot,
        now,
    })
}

#[must_use]
pub(super) fn github_found(account: Option<&Value>) -> Option<Found> {
    let account = account?;
    if account.get("installed").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let signed_in = account.get("signed_in").and_then(Value::as_bool) == Some(true);
    let now = if signed_in {
        Now::Done {
            detail: Some(format!(
                "Signed in as {}.",
                args::lenient_text(account, "login").unwrap_or_default()
            )),
        }
    } else if account.get("signing_in").is_some_and(Value::is_object) {
        Now::Busy
    } else {
        Now::Todo
    };
    Some(Found {
        id: RowId::GitHub,
        now,
    })
}

#[must_use]
pub(super) fn dictation_found(
    setup: Option<&Value>,
    copilot_key: Option<&CopilotKey>,
) -> Option<Found> {
    copilot_key?;
    let now = match args::lenient_text(setup?, "state")? {
        DICTATION_READY => Now::Done {
            detail: Some(DICTATION_READY_DETAIL.into()),
        },
        DICTATION_INSTALLING => Now::Busy,
        DICTATION_OFF | DICTATION_FAILED => Now::Todo,
        _ => return None,
    };
    Some(Found {
        id: RowId::Dictation,
        now,
    })
}

#[must_use]
pub(super) fn found(
    link: Option<&Value>,
    reader: Option<&Value>,
    fingerprint: Option<&Value>,
) -> Vec<Found> {
    let phone = link.and_then(phone_row);
    let prints = reader.and_then(|reader| fingerprint_row(reader, fingerprint));
    phone.into_iter().chain(prints).collect()
}

#[must_use]
pub(super) fn rows(
    found: &[Found],
    hidden: &BTreeSet<RowId>,
    remembered_done: &BTreeSet<RowId>,
) -> Vec<Row> {
    found
        .iter()
        .map(|found| {
            let (state, detail) = match &found.now {
                Now::Done { detail } => (RowState::Done, detail.clone()),
                _ if remembered_done.contains(&found.id) => (RowState::Done, None),
                _ if hidden.contains(&found.id) => (RowState::Hidden, None),
                Now::Busy => (RowState::Busy, None),
                Now::Todo => (RowState::Todo, None),
            };
            Row {
                id: found.id,
                state,
                detail,
            }
        })
        .collect()
}

#[must_use]
pub(super) fn left(rows: &[Row]) -> usize {
    rows.iter()
        .filter(|row| matches!(row.state, RowState::Todo | RowState::Busy))
        .count()
}

pub(super) fn done_now(found: &[Found]) -> impl Iterator<Item = RowId> {
    found
        .iter()
        .filter(|found| matches!(found.now, Now::Done { .. }))
        .map(|found| found.id)
}

fn phone_row(link: &Value) -> Option<Found> {
    if link.get("present").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let newest_device = link
        .get("devices")
        .and_then(Value::as_array)
        .and_then(|devices| devices.first());
    let now = match newest_device {
        Some(device) => Now::Done {
            detail: Some(format!(
                "Linked to {}.",
                args::lenient_text(device, "name").unwrap_or_default()
            )),
        },
        None if pairing_open(link) => Now::Busy,
        None => Now::Todo,
    };
    Some(Found {
        id: RowId::Phone,
        now,
    })
}

fn pairing_open(link: &Value) -> bool {
    let code_shown = link
        .get("pairing")
        .filter(|pairing| pairing.is_object())
        .is_some_and(|pairing| args::lenient_text(pairing, "ended").is_none_or(str::is_empty));
    let setup_network_up = link
        .get("setup")
        .and_then(|setup| args::lenient_text(setup, "state"))
        .is_some_and(|state| SETUP_NETWORK_UP.contains(&state));
    code_shown || setup_network_up
}

fn fingerprint_row(reader: &Value, fingerprint: Option<&Value>) -> Option<Found> {
    if args::lenient_text(reader, "reader") != Some(SUPPORTED_READER) {
        return None;
    }
    let first_print = fingerprint
        .filter(|fingerprint| fingerprint.get("read").and_then(Value::as_bool) == Some(true))
        .and_then(|fingerprint| fingerprint.get("prints"))
        .and_then(Value::as_array)
        .and_then(|prints| prints.first());
    let now = match first_print {
        Some(print) => Now::Done {
            detail: Some(format!(
                "{} added.",
                args::lenient_text(print, "name").unwrap_or_default()
            )),
        },
        None if adding_a_fingerprint(fingerprint) => Now::Busy,
        None => Now::Todo,
    };
    Some(Found {
        id: RowId::Fingerprint,
        now,
    })
}

fn adding_a_fingerprint(fingerprint: Option<&Value>) -> bool {
    fingerprint
        .and_then(|fingerprint| fingerprint.get("enrol"))
        .filter(|enrol| enrol.is_object())
        .is_some_and(|enrol| args::lenient_text(enrol, "phase") != Some(FAILED_ENROL))
}
