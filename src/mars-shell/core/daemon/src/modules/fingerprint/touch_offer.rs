use std::io;
use std::path::Path;
use std::time::Duration;

use tokio::task;

use super::admin_prompts;
use super::fprintd;
use crate::util::root_socket::{self, RootFailure};
use crate::util::system_root;

const OFFER_TOUCH: &str = "offer-touch";
const ANSWERED_WELL_INSIDE_THE_GATES_FRESHNESS: Duration = Duration::from_secs(4);

#[derive(Debug)]
pub(in crate::modules) enum TouchOffer {
    Made,
    SwitchedOff,
    Refused(RootFailure),
}

pub(in crate::modules) async fn offer_touch() -> TouchOffer {
    let root = system_root();
    if !switched_on(&root) {
        return TouchOffer::SwitchedOff;
    }
    let mut offering = task::spawn_blocking(move || offered(&root));
    let offered = tokio::select! {
        biased;
        () = fprintd::wake() => offering.await,
        offer = &mut offering => offer,
    };
    offered.unwrap_or_else(|error| TouchOffer::Refused(RootFailure::Io(io::Error::other(error))))
}

fn switched_on(root: &Path) -> bool {
    let switch = admin_prompts::read(root);
    switch.on && switch.unavailable.is_none()
}

fn offered(root: &Path) -> TouchOffer {
    let socket = root.join(admin_prompts::SOCKET);
    match root_socket::asked(
        &socket,
        OFFER_TOUCH,
        ANSWERED_WELL_INSIDE_THE_GATES_FRESHNESS,
    ) {
        Ok(()) => TouchOffer::Made,
        Err(failure) => TouchOffer::Refused(failure),
    }
}
