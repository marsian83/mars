use std::collections::BTreeMap;
use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UnixListener;
use tokio::sync::mpsc;
use tokio::sync::mpsc::Sender;
use tokio::task::Id;
use tokio::task::JoinSet;
use tokio::time;

use super::AllowedPeers;
use super::connection::run_connection;
use crate::state::ConnId;
use crate::state::Inbound;
use crate::state::Install;
use crate::state::InstallSteps;
use crate::state::run_engine;

const INBOUND_MESSAGES: usize = 256;
const MAX_CONNECTIONS: usize = 32;
const MAX_CONNECTIONS_PER_UID: usize = 8;
const ACCEPT_BACK_OFF: Duration = Duration::from_millis(200);

pub async fn serve<S: InstallSteps>(
    steps: Arc<S>,
    install: Install,
    listener: UnixListener,
    peers: AllowedPeers,
) -> io::Result<()> {
    let (inbound, received) = mpsc::channel(INBOUND_MESSAGES);
    tokio::select! {
        () = run_engine(steps, install, received) => Ok(()),
        () = accept_peers(&listener, &peers, inbound) => Ok(()),
    }
}

#[derive(Default)]
struct OpenConnections {
    by_uid: BTreeMap<u32, usize>,
    total: usize,
    uid_of: HashMap<Id, u32>,
}

impl OpenConnections {
    fn admits(&self, uid: u32) -> bool {
        self.total < MAX_CONNECTIONS
            && self.by_uid.get(&uid).copied().unwrap_or_default() < MAX_CONNECTIONS_PER_UID
    }

    fn opened(&mut self, task: Id, uid: u32) {
        self.uid_of.insert(task, uid);
        self.total += 1;
        *self.by_uid.entry(uid).or_default() += 1;
    }

    fn closed(&mut self, task: Id) {
        let Some(uid) = self.uid_of.remove(&task) else {
            return;
        };
        self.total = self.total.saturating_sub(1);
        if let Some(open) = self.by_uid.get_mut(&uid) {
            *open = open.saturating_sub(1);
            if *open == 0 {
                self.by_uid.remove(&uid);
            }
        }
    }
}

async fn accept_peers(listener: &UnixListener, peers: &AllowedPeers, inbound: Sender<Inbound>) {
    let mut connections = JoinSet::new();
    let mut open = OpenConnections::default();
    let mut connections_made = 0;
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            Some(ended) = connections.join_next_with_id() => {
                let task = match ended {
                    Ok((task, ())) => task,
                    Err(error) => error.id(),
                };
                open.closed(task);
                continue;
            }
        };
        let stream = match accepted {
            Ok((stream, _)) => stream,
            Err(error) => {
                report_accept_failure(&error);
                time::sleep(ACCEPT_BACK_OFF).await;
                continue;
            }
        };
        let Ok(peer) = stream.peer_cred() else {
            continue;
        };
        let uid = peer.uid();
        if !peers.admits(uid, peer.gid()) || !open.admits(uid) {
            continue;
        }
        connections_made += 1;
        let conn = ConnId(connections_made);
        let task = connections.spawn(run_connection(stream, conn, inbound.clone()));
        open.opened(task.id(), uid);
    }
}

#[expect(
    clippy::print_stderr,
    reason = "the engine's stderr is its journal, and a failed accept belongs to no install log"
)]
fn report_accept_failure(error: &io::Error) {
    eprintln!("accepting a connection failed, trying again shortly: {error}");
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn task_ids(count: usize) -> Vec<Id> {
        let mut tasks = JoinSet::new();
        let ids = (0..count).map(|_| tasks.spawn(async {}).id()).collect();
        tasks.join_all().await;
        ids
    }

    #[tokio::test]
    async fn one_uid_cannot_take_every_connection() {
        let mut open = OpenConnections::default();
        let tasks = task_ids(MAX_CONNECTIONS_PER_UID).await;
        for task in &tasks {
            assert!(open.admits(1000));
            open.opened(*task, 1000);
        }
        assert!(!open.admits(1000));
        assert!(open.admits(0));
        open.closed(tasks[0]);
        assert!(open.admits(1000));
    }

    #[tokio::test]
    async fn the_total_is_capped_across_uids() {
        let mut open = OpenConnections::default();
        for (number, task) in task_ids(MAX_CONNECTIONS).await.into_iter().enumerate() {
            open.opened(task, u32::try_from(number % 5).unwrap());
        }
        assert!(!open.admits(99));
    }
}
