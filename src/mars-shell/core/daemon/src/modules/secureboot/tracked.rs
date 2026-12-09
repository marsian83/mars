use std::mem;

use serde_json::{Value, json};

use super::firmware::Firmware;
use super::root_half::EnrollFailure;
use super::state::{Seen, StateRead};
use crate::mailbox::CmdError;

const DENIED: &str = "denied";
pub(super) const ENROLL_STOPPED: &str =
    "Secure Boot wasn't turned on: it stopped before it finished.";

#[derive(Debug, Default, PartialEq, Eq)]
enum Known {
    #[default]
    Unread,
    Read,
    Unavailable(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reading {
    #[default]
    Idle,
    Once,
    Again,
}

#[derive(Debug, Default)]
pub(super) struct Tracked {
    known: Known,
    firmware: Option<Firmware>,
    seen: Option<Seen>,
    message: Option<String>,
    keys_in_failure: Option<String>,
    enrolling: bool,
    reading: Reading,
}

impl Tracked {
    #[must_use]
    pub(super) fn of(firmware: Result<Firmware, CmdError>) -> Tracked {
        match firmware {
            Ok(firmware) => Tracked {
                known: if firmware.has_secure_boot() {
                    Known::Unread
                } else {
                    Known::Read
                },
                firmware: Some(firmware),
                ..Tracked::default()
            },
            Err(error) => Tracked {
                known: Known::Unavailable(error.msg),
                ..Tracked::default()
            },
        }
    }

    #[must_use]
    pub(super) fn firmware(&self) -> Option<Firmware> {
        self.firmware
    }

    #[must_use]
    pub(super) fn lacks_secure_boot(&self) -> bool {
        self.firmware
            .is_some_and(|firmware| !firmware.has_secure_boot())
    }

    #[must_use]
    pub(super) fn read_now(&mut self) -> bool {
        if self.enrolling || self.lacks_secure_boot() {
            return false;
        }
        if self.reading != Reading::Idle {
            if self.known != Known::Unread {
                self.reading = Reading::Again;
            }
            return false;
        }
        self.reading = Reading::Once;
        true
    }

    #[must_use]
    pub(super) fn read_done(&mut self, read: Result<StateRead, CmdError>) -> bool {
        let again = mem::take(&mut self.reading) == Reading::Again;
        self.take(read);
        again && self.read_now()
    }

    pub(super) fn enroll_started(&mut self) {
        self.enrolling = true;
        self.reading = Reading::Idle;
        self.message = None;
    }

    pub(super) fn enroll_done(
        &mut self,
        outcome: &Result<(), EnrollFailure>,
        after: Result<StateRead, CmdError>,
    ) {
        self.enrolling = false;
        self.take(after);
        match outcome {
            Ok(()) => self.keys_in_failure = None,
            Err(failure) if failure.keys_in => {
                self.keys_in_failure = Some(failure.error.msg.clone());
            }
            Err(failure) if failure.error.code != DENIED => {
                self.message = Some(failure.error.msg.clone());
            }
            Err(_) => {}
        }
    }

    #[must_use]
    pub(super) fn enroll_stopped(&mut self) -> bool {
        self.enrolling = false;
        self.message = Some(ENROLL_STOPPED.into());
        self.read_now()
    }

    pub(super) fn unfollowed(&mut self) {
        self.message = None;
    }

    #[must_use]
    pub(super) fn is_enrolling(&self) -> bool {
        self.enrolling
    }

    #[must_use]
    pub(super) fn published(&self) -> Value {
        let unavailable = match &self.known {
            Known::Unavailable(why) => Some(why.as_str()),
            Known::Unread | Known::Read => None,
        };
        let unfinished = self.seen.is_some_and(|seen| seen.unfinished);
        let keys_in_failure = self.keys_in_failure.as_deref().filter(|_| unfinished);
        json!({
            "read": self.known != Known::Unread,
            "applies": self.seen.is_some(),
            "state": self.seen.map(|seen| seen.state).unwrap_or_default(),
            "other_os": self.seen.is_some_and(|seen| seen.other_os),
            "enrolling": self.enrolling,
            "message": self.message.as_deref().or(keys_in_failure),
            "unfinished": unfinished,
            "sbctl": self.seen.is_none_or(|seen| seen.sbctl),
            "unavailable": unavailable,
            "firmware_setup": self.firmware.is_some_and(|firmware| firmware.opens_setup),
        })
    }

    fn take(&mut self, read: Result<StateRead, CmdError>) {
        match read {
            Ok(StateRead { firmware, seen }) => {
                if seen.map(|seen| seen.state) != self.seen.map(|seen| seen.state) {
                    self.message = None;
                }
                if !seen.is_some_and(|seen| seen.unfinished) {
                    self.keys_in_failure = None;
                }
                self.firmware = Some(firmware);
                self.seen = seen;
                self.known = Known::Read;
            }
            Err(error) => self.known = Known::Unavailable(error.msg),
        }
    }
}
