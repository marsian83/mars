use crate::hub::Hub;

pub const SESSION_TOPIC: &str = "session";
pub const BEHIND: &str = "behind";

#[must_use]
pub fn is_behind(hub: &Hub) -> bool {
    hub.get(SESSION_TOPIC)
        .is_some_and(|session| session[BEHIND] == true)
}
