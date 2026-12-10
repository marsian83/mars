mod listing;

use std::io;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::process::Stdio;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use zeroize::Zeroizing;

pub(crate) use listing::Network;
use listing::networks_of;

use crate::event::Event;

const NMCLI: &str = "/usr/bin/nmcli";
const LIST_EVERY: Duration = Duration::from_secs(10);
const JOIN_WAIT_SECONDS: &str = "30";
const NOT_FOUND_EXIT: i32 = 10;

pub(crate) enum WifiCommand {
    Watch(bool),
    Join {
        ssid: String,
        password: Zeroizing<String>,
    },
}

pub(crate) enum WifiNews {
    Listed(Vec<Network>),
    Joined(JoinResult),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JoinResult {
    Joined,
    NotFound,
    Failed,
}

#[must_use]
pub(crate) fn available() -> bool {
    Path::new(NMCLI).exists()
}

pub(crate) struct Wifi {
    commands: Sender<WifiCommand>,
}

impl Wifi {
    pub(crate) fn start(events: Sender<Event>) -> io::Result<Self> {
        let (commands, heard) = mpsc::channel();
        thread::Builder::new()
            .name("wifi".to_owned())
            .spawn(move || run(&heard, &events))?;
        Ok(Self { commands })
    }

    pub(crate) fn order(&self, command: WifiCommand) {
        self.commands.send(command).ok();
    }
}

fn run(commands: &Receiver<WifiCommand>, events: &Sender<Event>) {
    let mut watching = false;
    loop {
        let heard = if watching {
            commands.recv_timeout(LIST_EVERY)
        } else {
            commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let news = match heard {
            Ok(WifiCommand::Watch(on)) => {
                watching = on;
                if !on {
                    continue;
                }
                WifiNews::Listed(list())
            }
            Ok(WifiCommand::Join { ssid, password }) => WifiNews::Joined(join(&ssid, &password)),
            Err(RecvTimeoutError::Timeout) => WifiNews::Listed(list()),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if events.send(Event::Wifi(news)).is_err() {
            return;
        }
    }
}

fn list() -> Vec<Network> {
    let listed = Command::new(NMCLI)
        .args(["-t", "-e", "yes", "-f", "IN-USE,SSID,SECURITY,SIGNAL"])
        .args(["device", "wifi", "list", "--rescan", "auto"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match listed {
        Ok(output) if output.status.success() => {
            networks_of(&String::from_utf8_lossy(&output.stdout))
        }
        _ => Vec::new(),
    }
}

fn join(ssid: &str, password: &str) -> JoinResult {
    let mut command = Command::new(NMCLI);
    command.args(["--wait", JOIN_WAIT_SECONDS]);
    if !password.is_empty() {
        command.arg("--ask");
    }
    command
        .args(["device", "wifi", "connect", ssid])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return JoinResult::Failed;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let line = Zeroizing::new(format!("{password}\n"));
        if !password.is_empty() && stdin.write_all(line.as_bytes()).is_err() {
            child.kill().ok();
        }
    }
    match child.wait().map(|status| status.code()) {
        Ok(Some(0)) => JoinResult::Joined,
        Ok(Some(NOT_FOUND_EXIT)) => JoinResult::NotFound,
        _ => JoinResult::Failed,
    }
}
