use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{Mutex, watch};

use super::Done;
use super::address::Address;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::{send_if_listening, xdg};

const FILE: &str = "mars/servers";
const KEPT: usize = 8;

#[must_use]
fn file() -> PathBuf {
    xdg::state().join(FILE)
}

fn read(file: &Path) -> io::Result<Vec<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(text
            .lines()
            .filter(|line| Address::parse(line).is_ok())
            .map(String::from)
            .collect()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn write(file: &Path, servers: &[String]) -> io::Result<()> {
    let mut text = servers.join("\n");
    text.push('\n');
    write_atomically(file, text.as_bytes(), Link::WriteTarget)
}

#[must_use]
fn with_first(servers: Vec<String>, address: &str) -> Vec<String> {
    let mut kept = vec![address.to_string()];
    kept.extend(servers.into_iter().filter(|known| known != address));
    kept.truncate(KEPT);
    kept
}

fn remember(file: &Path, address: &str) -> io::Result<Vec<String>> {
    let servers = with_first(read(file)?, address);
    write(file, &servers)?;
    Ok(servers)
}

fn forget(file: &Path, address: &str) -> io::Result<Vec<String>> {
    let mut servers = read(file)?;
    servers.retain(|known| known != address);
    write(file, &servers)?;
    Ok(servers)
}

#[must_use]
fn rows(servers: &[String]) -> Vec<Value> {
    servers
        .iter()
        .filter_map(|text| Address::parse(text).ok())
        .map(|address| json!({"id": address.as_str(), "uri": address.as_str(), "server": address.server()}))
        .collect()
}

pub(super) enum Change {
    Read,
    Remember(String),
    Forget(String),
}

pub(super) struct RecentServers {
    pub followed: watch::Receiver<bool>,
    known: Option<Vec<String>>,
    writes: Arc<Mutex<()>>,
}

impl RecentServers {
    #[must_use]
    pub(super) fn new(followed: watch::Receiver<bool>) -> RecentServers {
        RecentServers {
            followed,
            known: None,
            writes: Arc::new(Mutex::new(())),
        }
    }

    pub(super) fn change(
        &self,
        change: Change,
        told: UnboundedSender<Done>,
    ) -> impl Future<Output = io::Result<()>> + use<> {
        let writes = Arc::clone(&self.writes);
        async move {
            let held = writes.lock_owned().await;
            let done = tokio::task::spawn_blocking(move || {
                let file = file();
                let servers = match change {
                    Change::Read => read(&file),
                    Change::Remember(address) => remember(&file, &address),
                    Change::Forget(address) => forget(&file, &address),
                }?;
                send_if_listening(&told, Done::Servers(servers));
                drop(held);
                Ok(())
            });
            done.await.map_err(io::Error::other)?
        }
    }

    pub(super) fn learned(&mut self, servers: Vec<String>) {
        self.known = Some(servers);
    }

    pub(super) fn unfollowed(&mut self) {
        self.known = None;
    }

    #[must_use]
    pub(super) fn rows(&self) -> Option<Vec<Value>> {
        self.known.as_deref().map(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_server_comes_first_once() {
        let known: Vec<String> = ["sftp://a", "sftp://b", "sftp://c"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            with_first(known, "sftp://b"),
            ["sftp://b", "sftp://a", "sftp://c"]
        );
        let many: Vec<String> = (0..KEPT).map(|n| format!("sftp://h{n}")).collect();
        let kept = with_first(many, "sftp://new");
        assert_eq!(kept.len(), KEPT);
        assert_eq!(kept[0], "sftp://new");
    }
}
