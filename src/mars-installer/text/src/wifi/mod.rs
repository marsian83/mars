mod agent;
mod bus;
mod listing;
mod outcome;
mod worker;

use std::fs;
use std::io;
use std::sync::mpsc::Sender;
use std::thread;

use tokio::runtime;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedSender;
use zeroize::Zeroizing;

pub(crate) use listing::Network;
pub(crate) use outcome::JoinResult;

use crate::event::Event;

const RADIOS: &str = "/sys/class/ieee80211";

pub(crate) enum WifiCommand {
    Watch(bool),
    Join {
        ssid: String,
        password: Zeroizing<String>,
    },
    Stop,
}

pub(crate) enum WifiNews {
    Listed(Vec<Network>),
    NoDevice,
    NoAnswer,
    Joined(JoinResult),
}

#[must_use]
pub(crate) fn available() -> bool {
    fs::read_dir(RADIOS).is_ok_and(|mut radios| radios.next().is_some())
}

pub(crate) struct Wifi {
    commands: UnboundedSender<WifiCommand>,
}

impl Wifi {
    pub(crate) fn start(events: Sender<Event>) -> io::Result<Self> {
        let runtime = runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (commands, heard) = mpsc::unbounded_channel();
        thread::Builder::new()
            .name("wifi".to_owned())
            .spawn(move || runtime.block_on(worker::run(heard, events)))?;
        Ok(Self { commands })
    }

    pub(crate) fn order(&self, command: WifiCommand) {
        self.commands.send(command).ok();
    }
}
