use std::io;
use std::sync::Arc;

use tokio::net::UnixListener;
use tokio::sync::mpsc;
use tokio::sync::mpsc::Sender;
use tokio::task::JoinSet;

use super::AllowedPeers;
use super::connection::run_connection;
use crate::state::ConnId;
use crate::state::Inbound;
use crate::state::Install;
use crate::state::InstallSteps;
use crate::state::run_engine;

const INBOUND_MESSAGES: usize = 256;

pub async fn serve<S: InstallSteps>(
    steps: Arc<S>,
    install: Install,
    listener: UnixListener,
    peers: AllowedPeers,
) -> io::Result<()> {
    let (inbound, received) = mpsc::channel(INBOUND_MESSAGES);
    tokio::select! {
        () = run_engine(steps, install, received) => Ok(()),
        accepted = accept_peers(&listener, &peers, inbound) => accepted,
    }
}

async fn accept_peers(
    listener: &UnixListener,
    peers: &AllowedPeers,
    inbound: Sender<Inbound>,
) -> io::Result<()> {
    let mut connections = JoinSet::new();
    let mut connections_made = 0;
    loop {
        let (stream, _) = listener.accept().await?;
        let Ok(peer) = stream.peer_cred() else {
            continue;
        };
        if !peers.admits(peer.uid(), peer.gid()) {
            continue;
        }
        connections_made += 1;
        let conn = ConnId(connections_made);
        connections.spawn(run_connection(stream, conn, inbound.clone()));
        while connections.try_join_next().is_some() {}
    }
}
