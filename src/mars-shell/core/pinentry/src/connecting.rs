use std::fs;
use std::os::unix::process;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mars_core_proto::client::Client;
use mars_core_proto::{Role, paths};
use serde_json::{Value, json};

const CORE_ANSWERS_WITHIN: Duration = Duration::from_secs(1);
const GPG_AGENT: &str = "gpg-agent";

pub(crate) fn connect() -> Option<Client> {
    if !called_by_gpg_agent() {
        return None;
    }
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        if let Some(client) = open_session() {
            sender.send(client).ok();
        }
    });
    receiver.recv_timeout(CORE_ANSWERS_WITHIN).ok()
}

fn called_by_gpg_agent() -> bool {
    fs::read_to_string(format!("/proc/{}/comm", process::parent_id()))
        .is_ok_and(|name| name.trim_end() == GPG_AGENT)
}

fn open_session() -> Option<Client> {
    let mut client = Client::connect(&paths::live_dir().join(paths::SOCKET), Role::Ctl).ok()?;
    let refused = client
        .call("pinentry.begin", json!({ "pid": Value::Null }))
        .ok()?
        .is_err();
    (!refused).then_some(client)
}
