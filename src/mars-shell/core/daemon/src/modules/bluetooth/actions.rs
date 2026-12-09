use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::view::{BLUEZ, DEVICE};
use crate::mailbox::Reply;
use crate::util::bus_call::{CallError, Target};
use crate::util::expiring::Expiring;

mod commands;
mod discovery;
mod pairing;
mod prompt;

use prompt::Prompt;

const ERROR_LASTS: Duration = Duration::from_secs(8);
const CALL_WITHIN: Duration = Duration::from_secs(25);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Busy {
    Connecting,
    Disconnecting,
    Pairing,
}

impl Busy {
    fn label(self) -> &'static str {
        match self {
            Busy::Connecting => "Connecting…",
            Busy::Disconnecting => "Disconnecting…",
            Busy::Pairing => "Pairing…",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Busy::Connecting => "connecting",
            Busy::Disconnecting => "disconnecting",
            Busy::Pairing => "pairing",
        }
    }
}

pub(super) enum Act {
    Registered(String),
    Paired(String),
    Connect(String),
    Disconnect(String),
    Forget,
    Power,
}

pub(super) struct Finished {
    act: Act,
    outcome: Result<(), CallError>,
    reply: Reply,
}

pub(super) struct Acting {
    busy: BTreeMap<String, Busy>,
    row_errors: BTreeMap<String, Expiring>,
    panel_error: Option<Expiring>,
    pairing: Option<String>,
    called_off: bool,
    prompt: Option<Prompt>,
    pub discovery: Option<String>,
    finished: mpsc::UnboundedSender<Finished>,
}

impl Acting {
    pub(super) fn new(finished: mpsc::UnboundedSender<Finished>) -> Acting {
        Acting {
            busy: BTreeMap::new(),
            row_errors: BTreeMap::new(),
            panel_error: None,
            pairing: None,
            called_off: false,
            prompt: None,
            discovery: None,
            finished,
        }
    }

    pub(super) fn next_expiry(&self) -> Option<Instant> {
        self.row_errors
            .values()
            .chain(&self.panel_error)
            .map(|error| error.until)
            .min()
    }

    pub(super) fn expire(&mut self, now: Instant) {
        self.row_errors.retain(|_, error| error.is_live(now));
        self.panel_error = self.panel_error.take().filter(|error| error.is_live(now));
    }

    pub(super) fn overlay(&self, state: &mut Value, rows: &mut [Value]) {
        if let Some(error) = &self.panel_error {
            state["error"] = error.text.clone().into();
        }
        let prompted = self.prompt.as_ref().map(|p| p.device.as_str());
        for row in rows {
            let id = row["id"].as_str().unwrap_or_default().to_string();
            if let Some(busy) = self.busy.get(&id) {
                row["busy"] = busy.name().into();
                row["sub"] = if prompted == Some(id.as_str()) {
                    Value::Null
                } else {
                    busy.label().into()
                };
            } else if let Some(error) = self.row_errors.get(&id) {
                row["sub"] = error.text.clone().into();
                row["error"] = error.text.clone().into();
            }
        }
    }

    fn fail_row(&mut self, device: String, text: &str) {
        self.row_errors
            .insert(device, Expiring::lasting(text.into(), ERROR_LASTS));
    }
}

fn device_target(path: &str) -> Target<'_> {
    Target {
        service: BLUEZ,
        path,
        interface: DEVICE,
    }
}
