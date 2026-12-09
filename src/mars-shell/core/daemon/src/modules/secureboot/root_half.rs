use std::path::PathBuf;

use super::firmware::Firmware;
use super::state::{self, Machine, StateRead};
use crate::mailbox::CmdError;
use crate::util;
use crate::util::root_socket::{self, PASSWORD_ASK_WITHIN, READ_WITHIN, RootFailure, Wording};

const SOCKET: &str = "run/mars/secureboot.sock";
const STATUS: &str = "status";
const ENROLL: &str = "enroll";
const FAILED: &str = "failed";
const HELPER_FAILED: &str = "failed: ";
const HELPER_REFUSED: &str = "refused: ";
const HELPER_KEYS_IN: &str = "failed: the keys went in, but ";
const WORDING: Wording = Wording {
    not_set_up: "Secure Boot can't be turned on from here until the next update.",
    denied: "Secure Boot wasn't turned on: not allowed.",
    unanswered: "Secure Boot didn't answer. Try again in a moment.",
};

pub(super) struct RootHalf {
    root: PathBuf,
}

#[derive(Debug)]
pub(super) struct EnrollFailure {
    pub(super) error: CmdError,
    pub(super) keys_in: bool,
}

impl From<CmdError> for EnrollFailure {
    fn from(error: CmdError) -> EnrollFailure {
        EnrollFailure {
            error,
            keys_in: false,
        }
    }
}

impl RootHalf {
    #[must_use]
    pub(super) fn of_system() -> RootHalf {
        RootHalf::at(util::system_root())
    }

    #[must_use]
    pub(super) fn at(root: PathBuf) -> RootHalf {
        RootHalf { root }
    }

    pub(super) fn firmware(&self) -> Result<Firmware, CmdError> {
        Firmware::read(&self.root).map_err(|unreadable| {
            CmdError::new(
                FAILED,
                format!("Secure Boot couldn't be checked: {unreadable}."),
            )
        })
    }

    pub(super) fn state(&self) -> Result<StateRead, CmdError> {
        let firmware = self.firmware()?;
        if !firmware.has_secure_boot() {
            return Ok(StateRead {
                firmware,
                seen: None,
            });
        }
        let machine = self.machine()?;
        Ok(StateRead {
            firmware,
            seen: state::state_of(firmware, machine),
        })
    }

    pub(super) fn machine(&self) -> Result<Machine, CmdError> {
        let told = root_socket::told(&self.root.join(SOCKET), STATUS, READ_WITHIN)
            .map_err(|failure| in_words(&failure, "Secure Boot couldn't be checked"))?;
        serde_json::from_str(&told).map_err(|error| {
            CmdError::new(FAILED, format!("Secure Boot couldn't be checked: {error}."))
        })
    }

    pub(super) fn enroll(&self) -> Result<(), EnrollFailure> {
        root_socket::asked(&self.root.join(SOCKET), ENROLL, PASSWORD_ASK_WITHIN).map_err(
            |failure| EnrollFailure {
                keys_in: left_keys_in(&failure),
                error: in_words(&failure, "Secure Boot wasn't turned on"),
            },
        )
    }
}

fn left_keys_in(failure: &RootFailure) -> bool {
    matches!(failure, RootFailure::Refused(reason) if reason.starts_with(HELPER_KEYS_IN))
}

fn in_words(failure: &RootFailure, outcome: &str) -> CmdError {
    let RootFailure::Refused(reason) = failure else {
        return failure.to_cmd_error(&WORDING);
    };
    match reason
        .strip_prefix(HELPER_FAILED)
        .or_else(|| reason.strip_prefix(HELPER_REFUSED))
    {
        Some(said) => CmdError::new(
            FAILED,
            format!("{outcome}: {}.", said.trim_end_matches('.')),
        ),
        None => failure.to_cmd_error(&WORDING),
    }
}
