use std::collections::BTreeSet;
use std::sync::Arc;

use mars_core_proto::Role;

use super::inner::{Inner, close_unfollowed};
use super::outbox::Outbox;

pub type ClientId = u64;

pub(super) struct Client {
    pub(super) role: Role,
    pub(super) out: Arc<Outbox>,
    pub(super) subs: BTreeSet<String>,
    pub(super) shown: Vec<String>,
}

pub(super) fn remove_client(hub: &mut Inner, id: ClientId, why: &str) {
    let Some(connection) = hub.clients.remove(&id) else {
        return;
    };
    for name in &connection.subs {
        if let Some(entry) = hub.topics.get_mut(name) {
            entry.remove_subscriber(id);
        }
    }
    let followed: Vec<String> = connection.subs.iter().cloned().collect();
    close_unfollowed(hub, &followed);
    if hub.ui == Some(id) {
        hub.ui = None;
    }
    if hub.locker == Some(id) {
        hub.locker = None;
    }
    connection.out.close(why);
}
