use std::fmt::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::args;
use crate::mailbox::CmdError;
use crate::util::root_socket::{self, PASSWORD_ASK_WITHIN, READ_WITHIN, RootFailure, Wording};
use crate::util::system_root;

const SOCKET: &str = "run/mars/wifi-network.sock";
const STATUS: &str = "status";
const PASSWORD: &str = "password";
const FAILED: &str = "failed";
const WORDING: Wording = Wording {
    not_set_up: "Network settings aren't set up yet: run setup.sh.",
    denied: "The network wasn't changed: not allowed.",
    unanswered: "The network settings helper didn't answer.",
};
const SPACED: &str = "An address can't contain spaces.";
const NO_SERVERS: &str = "Add at least one DNS server.";
const PASSWORD_UNREADABLE: &str = "The saved password couldn't be read.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SavedNetwork {
    name: String,
    kind: String,
}

impl SavedNetwork {
    #[must_use]
    pub(super) fn of(name: &str, kind: &str) -> SavedNetwork {
        SavedNetwork {
            name: name.to_owned(),
            kind: kind.to_owned(),
        }
    }

    #[must_use]
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    fn named(&self) -> String {
        let ssid_hex = self.name.bytes().fold(String::new(), |mut hex, byte| {
            write!(hex, "{byte:02x}").expect("writing to a String never fails");
            hex
        });
        format!("{ssid_hex} {}", self.kind)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Addressing {
    manual: bool,
    address: String,
    mask: String,
    router: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Resolving {
    manual: bool,
    servers: Vec<String>,
    #[serde(default)]
    max: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct NetworkSettings {
    private: bool,
    has_password: bool,
    managed: bool,
    ip: Addressing,
    dns: Resolving,
}

#[derive(Debug)]
pub(super) enum Unread {
    ForNow(CmdError),
    ForGood(CmdError),
}

impl Unread {
    fn of(failure: &RootFailure) -> Unread {
        let error = failure.to_cmd_error(&WORDING);
        if failure.is_passing() {
            Unread::ForNow(error)
        } else {
            Unread::ForGood(error)
        }
    }

    #[must_use]
    pub(super) fn error(&self) -> &CmdError {
        match self {
            Unread::ForNow(error) | Unread::ForGood(error) => error,
        }
    }
}

#[derive(Deserialize)]
struct SavedPassword {
    password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HardwareAddress {
    Private,
    Real,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TakesEffect {
    AtNextJoin,
    OnTheLink,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    Address(HardwareAddress),
    AutomaticIp,
    ManualIp {
        address: String,
        mask: String,
        router: String,
    },
    AutomaticDns,
    ManualDns(Vec<String>),
}

impl Change {
    pub(super) fn address(args: &Value) -> Result<Change, CmdError> {
        let address = if args::flag(args, "on")? {
            HardwareAddress::Private
        } else {
            HardwareAddress::Real
        };
        Ok(Change::Address(address))
    }

    pub(super) fn ip(args: &Value) -> Result<Change, CmdError> {
        if !args::flag(args, "manual")? {
            return Ok(Change::AutomaticIp);
        }
        Ok(Change::ManualIp {
            address: one_word(args::text(args, "address")?, "IP address")?,
            mask: one_word(args::text(args, "mask")?, "subnet mask")?,
            router: one_word(args::text(args, "router")?, "router")?,
        })
    }

    pub(super) fn dns(args: &Value) -> Result<Change, CmdError> {
        if !args::flag(args, "manual")? {
            return Ok(Change::AutomaticDns);
        }
        let servers: Vec<String> = match args.get("servers") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(servers)) => {
                servers.iter().map(server_word).collect::<Result<_, _>>()?
            }
            Some(_) => return Err(CmdError::bad_request("servers: a list".into())),
        };
        if servers.is_empty() {
            return Err(CmdError::new(FAILED, NO_SERVERS.into()));
        }
        Ok(Change::ManualDns(servers))
    }

    #[must_use]
    pub(super) fn takes_effect(&self) -> TakesEffect {
        match self {
            Change::Address(_) => TakesEffect::AtNextJoin,
            Change::AutomaticIp
            | Change::ManualIp { .. }
            | Change::AutomaticDns
            | Change::ManualDns(_) => TakesEffect::OnTheLink,
        }
    }

    fn request(&self, network: &SavedNetwork) -> String {
        let (verb, mode, values): (&str, &str, Vec<&str>) = match self {
            Change::Address(HardwareAddress::Private) => ("address", "private", Vec::new()),
            Change::Address(HardwareAddress::Real) => ("address", "real", Vec::new()),
            Change::AutomaticIp => ("ip", "auto", Vec::new()),
            Change::ManualIp {
                address,
                mask,
                router,
            } => (
                "ip",
                "manual",
                vec![address.as_str(), mask.as_str(), router.as_str()],
            ),
            Change::AutomaticDns => ("dns", "auto", Vec::new()),
            Change::ManualDns(servers) => (
                "dns",
                "manual",
                servers.iter().map(String::as_str).collect(),
            ),
        };
        let named = network.named();
        let mut words = vec![verb, mode, named.as_str()];
        words.extend(values);
        words.join(" ")
    }
}

fn server_word(server: &Value) -> Result<String, CmdError> {
    let server = server
        .as_str()
        .ok_or_else(|| CmdError::bad_request("servers: strings".into()))?;
    one_word(server, "DNS server")
}

fn one_word(text: &str, called: &str) -> Result<String, CmdError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(CmdError::new(FAILED, format!("Fill in the {called}.")));
    }
    if text.contains(char::is_whitespace) {
        return Err(CmdError::new(FAILED, SPACED.into()));
    }
    Ok(text.to_owned())
}

pub(super) struct RootHalf {
    socket: PathBuf,
}

impl RootHalf {
    #[must_use]
    pub(super) fn of_system() -> RootHalf {
        RootHalf {
            socket: system_root().join(SOCKET),
        }
    }

    pub(super) fn settings(&self, network: &SavedNetwork) -> Result<NetworkSettings, Unread> {
        let request = format!("{STATUS} {}", network.named());
        let told = root_socket::told(&self.socket, &request, READ_WITHIN)
            .map_err(|failure| Unread::of(&failure))?;
        serde_json::from_str(&told).map_err(|error| {
            Unread::ForGood(CmdError::new(
                FAILED,
                format!("the network's settings didn't read: {error}"),
            ))
        })
    }

    pub(super) fn change(&self, network: &SavedNetwork, change: &Change) -> Result<(), CmdError> {
        root_socket::asked(&self.socket, &change.request(network), PASSWORD_ASK_WITHIN)
            .map_err(|failure| failure.to_cmd_error(&WORDING))
    }

    pub(super) fn password(&self, network: &SavedNetwork) -> Result<String, CmdError> {
        let request = format!("{PASSWORD} {}", network.named());
        let told = root_socket::told_secret(&self.socket, &request, PASSWORD_ASK_WITHIN)
            .map_err(|failure| failure.to_cmd_error(&WORDING))?;
        let Ok(saved) = serde_json::from_str::<SavedPassword>(&told) else {
            return Err(CmdError::new(FAILED, PASSWORD_UNREADABLE.into()));
        };
        Ok(saved.password)
    }
}

#[cfg(test)]
mod tests;
