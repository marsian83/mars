use std::future::Future;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use grammers_client::peer::{Participant, Peer, Role, User};
use grammers_client::{Client, InvocationError};
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

use crate::telegram::{Tg, sync};

pub(super) const LOOKUP: Duration = Duration::from_secs(15);
const MEMBERS: usize = 200;

pub(super) async fn timed<T>(
    what: &str,
    f: impl Future<Output = Result<T, InvocationError>>,
) -> Result<T> {
    tokio::time::timeout(LOOKUP, f)
        .await
        .map_err(|_| anyhow!("{what} didn't come"))?
        .map_err(|e| anyhow!("{e}"))
}

pub(super) fn unchanged(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(rpc) if rpc.name.ends_with("_NOT_MODIFIED"))
}

pub(super) async fn full_chat(
    client: &Client,
    peer: PeerRef,
) -> Result<tl::types::messages::ChatFull> {
    let full = match peer.id.kind() {
        PeerKind::Chat => {
            timed(
                "the group's details",
                client.invoke(&tl::functions::messages::GetFullChat {
                    chat_id: peer.into(),
                }),
            )
            .await?
        }
        PeerKind::Channel => {
            timed(
                "the group's details",
                client.invoke(&tl::functions::channels::GetFullChannel {
                    channel: peer.into(),
                }),
            )
            .await?
        }
        PeerKind::User => bail!("a person's chat isn't a group"),
    };
    let tl::enums::messages::ChatFull::Full(full) = full;
    Ok(full)
}

fn role(participant: &Participant) -> Option<&'static str> {
    match participant.role {
        Role::Creator(_) => Some("owner"),
        Role::Admin(_) => Some("admin"),
        Role::Banned(_) | Role::Left(_) => None,
        _ => Some("member"),
    }
}

pub(super) async fn participants(
    tg: &Tg,
    client: &Client,
    peer: PeerRef,
) -> Result<Vec<(Participant, &'static str)>> {
    let mut found = Vec::new();
    let mut members = client.iter_participants(peer);
    while found.len() < MEMBERS {
        let Some(participant) = timed("the members", members.next()).await? else {
            break;
        };
        let Some(role) = role(&participant) else {
            continue;
        };
        sync::remember(tg, &Peer::User(participant.user.clone()));
        found.push((participant, role));
    }
    Ok(found)
}

pub(super) fn is_me(tg: &Tg, user: &User) -> bool {
    user.is_self() || sync::chat_id(user.id()) == tg.me()
}
