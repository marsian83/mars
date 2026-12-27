use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::{self, JoinError, JoinHandle};
use tokio::time::Instant;

use super::error::VpnError;
use super::model::{self, Files, Paths};
use super::one_change::OneChange;
use super::state_file::save_state;
use crate::module::Ctx;
use crate::util::root_socket::{self, PASSWORD_ASK_WITHIN, READ_WITHIN, RootFailure};
use crate::util::sleep_until;

const NOT_ON_A_NETWORK_YET: &str = "not on a network yet";
const DENIED: &str = "denied";
const NOT_ALLOWED: &str = "The network wasn't changed: not allowed.";
const JOINING_SETTLES_WITHIN: Duration = Duration::from_secs(2);
const READ_IN_TURN_WITHIN: Duration = Duration::from_secs(2);
const ASKED_AGAIN_AFTER: Duration = Duration::from_secs(5);
const ASKED_AGAIN_WITHIN: Duration = Duration::from_mins(5);

#[derive(Debug, Deserialize)]
struct AtTheRoot {
    decided: bool,
    wifi: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mirrored {
    Same,
    WaitsForANetwork,
    NotAnswered,
}

pub(super) fn set(
    paths: &Paths,
    ssid: &str,
    trusted: bool,
    one_change: &OneChange,
) -> Result<(), VpnError> {
    let verb = if trusted {
        "trust-wifi"
    } else {
        "untrust-wifi"
    };
    let is_kept_there = kept_at_the_root(paths)?;
    if is_kept_there {
        let request = format!("{verb} {}", json!({ "name": ssid }));
        root_socket::asked(&paths.firewall, &request, PASSWORD_ASK_WITHIN).map_err(refusal)?;
    }
    let _turn = one_change.wait_turn();
    if is_kept_there && let Ok(root) = at_the_root(paths, READ_IN_TURN_WITHIN) {
        return keep(paths, root.wifi);
    }
    let mut networks = copied(paths);
    networks.retain(|network| network != ssid);
    if trusted {
        networks.push(ssid.to_string());
    }
    keep(paths, networks)
}

fn kept_at_the_root(paths: &Paths) -> Result<bool, VpnError> {
    match at_the_root(paths, READ_WITHIN) {
        Ok(root) => Ok(root.decided),
        Err(failure) if failure.is_not_set_up() => Ok(false),
        Err(failure) => Err(refusal(failure)),
    }
}

fn refusal(failure: RootFailure) -> VpnError {
    match failure {
        RootFailure::Refused(reason) if reason == DENIED => VpnError::Refused(NOT_ALLOWED.into()),
        RootFailure::Refused(reason) => VpnError::Refused(reason),
        RootFailure::Io(error) => VpnError::Io(error),
        RootFailure::Unanswered => VpnError::Refused(RootFailure::Unanswered.to_string()),
    }
}

fn at_the_root(paths: &Paths, within: Duration) -> Result<AtTheRoot, RootFailure> {
    let told = root_socket::told(&paths.firewall, "trusted {}", within)?;
    serde_json::from_str(&told).map_err(|error| RootFailure::Refused(error.to_string()))
}

fn keep(paths: &Paths, mut networks: Vec<String>) -> Result<(), VpnError> {
    networks.sort();
    let value = if networks.is_empty() {
        Value::Null
    } else {
        networks.into()
    };
    save_state(paths, vec![("trusted", value)])?;
    Ok(())
}

fn first_choices(files: &Files) -> String {
    let connects_by_itself = files.auto_on() && !files.profiles().is_empty();
    let networks = json!({
        "wifi": model::trusted(files),
        "current": !connects_by_itself,
    });
    format!("seed {networks}")
}

fn mirror(paths: &Paths, one_change: &OneChange) -> Result<Mirrored, VpnError> {
    let mut root = match at_the_root(paths, READ_WITHIN) {
        Ok(root) => root,
        Err(failure) if failure.is_not_set_up() => return Ok(Mirrored::Same),
        Err(failure) => return left_for_later(failure),
    };
    if !root.decided {
        let seed = first_choices(&model::read(paths));
        match root_socket::asked(&paths.firewall, &seed, READ_WITHIN) {
            Ok(()) => match at_the_root(paths, READ_WITHIN) {
                Ok(seeded) => root = seeded,
                Err(failure) => return left_for_later(failure),
            },
            Err(RootFailure::Refused(reason)) if reason == NOT_ON_A_NETWORK_YET => {
                return Ok(Mirrored::WaitsForANetwork);
            }
            Err(failure) => return left_for_later(failure),
        }
    }
    if copied(paths) == root.wifi {
        return Ok(Mirrored::Same);
    }
    let _turn = one_change.wait_turn();
    match at_the_root(paths, READ_IN_TURN_WITHIN) {
        Ok(root) if copied(paths) == root.wifi => Ok(Mirrored::Same),
        Ok(root) => keep(paths, root.wifi).map(|()| Mirrored::Same),
        Err(failure) => left_for_later(failure),
    }
}

fn left_for_later(failure: RootFailure) -> Result<Mirrored, VpnError> {
    if failure.is_passing() {
        return Ok(Mirrored::NotAnswered);
    }
    Err(refusal(failure))
}

fn copied(paths: &Paths) -> Vec<String> {
    model::trusted(&model::read(paths))
}

pub(super) struct Mirroring {
    paths: Paths,
    one_change: OneChange,
    due: Option<Instant>,
    running: Option<JoinHandle<Result<Mirrored, VpnError>>>,
    waits_for_a_network: bool,
    asked_again_after: Duration,
    acts: bool,
}

impl Mirroring {
    pub(super) fn new(ctx: &Ctx, paths: &Paths, one_change: OneChange) -> Mirroring {
        let acts = ctx.acting().is_ok();
        Mirroring {
            paths: paths.clone(),
            one_change,
            due: acts.then(Instant::now),
            running: None,
            waits_for_a_network: false,
            asked_again_after: ASKED_AGAIN_AFTER,
            acts,
        }
    }

    pub(super) fn changed_at_the_root(&mut self) {
        if self.acts {
            self.due = Some(Instant::now());
            self.asked_again_after = ASKED_AGAIN_AFTER;
        }
    }

    pub(super) fn networks_changed(&mut self) {
        if self.waits_for_a_network {
            self.due = Some(Instant::now() + JOINING_SETTLES_WITHIN);
        }
    }

    pub(super) async fn step(&mut self) {
        if let Some(running) = &mut self.running {
            let done = running.await;
            self.running = None;
            self.note(done);
            return;
        }
        sleep_until(self.due).await;
        self.due = None;
        let paths = self.paths.clone();
        let one_change = self.one_change.clone();
        self.running = Some(task::spawn_blocking(move || mirror(&paths, &one_change)));
    }

    fn note(&mut self, done: Result<Result<Mirrored, VpnError>, JoinError>) {
        match done.map_err(VpnError::from).flatten() {
            Ok(mirrored) => {
                self.waits_for_a_network = mirrored == Mirrored::WaitsForANetwork;
                if mirrored == Mirrored::NotAnswered {
                    let after = self.asked_again_after;
                    self.due.get_or_insert_with(|| Instant::now() + after);
                    self.asked_again_after = (after * 2).min(ASKED_AGAIN_WITHIN);
                } else {
                    self.asked_again_after = ASKED_AGAIN_AFTER;
                }
            }
            Err(error) => log::info!("vpn: the firewall's trusted networks: {error}"),
        }
    }
}
