use std::fmt;

pub(in crate::slack) const DEAD: [&str; 4] = [
    "invalid_auth",
    "not_authed",
    "token_revoked",
    "account_inactive",
];
pub(super) const REFUSED: [&str; 4] = [
    "team_is_restricted",
    "not_allowed_token_type",
    "unknown_method",
    "enterprise_is_restricted",
];

#[derive(Debug)]
pub(in crate::slack) struct Dead(pub String);

impl fmt::Display for Dead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Slack signed this session out ({})", self.0)
    }
}

impl std::error::Error for Dead {}

#[derive(Debug)]
pub(in crate::slack) struct Failed {
    pub method: String,
    pub code: String,
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Slack refused {}: {}", self.method, self.code)
    }
}

impl std::error::Error for Failed {}

#[derive(Debug)]
pub(in crate::slack) struct Unavailable(pub String);

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "this workspace doesn't allow {}", self.0)
    }
}

impl std::error::Error for Unavailable {}

pub(in crate::slack) fn is_code(e: &anyhow::Error, code: &str) -> bool {
    e.downcast_ref::<Failed>()
        .is_some_and(|failed| failed.code == code)
}

pub(super) fn web_client_only(method: &str) -> bool {
    method.starts_with("client.")
        || method.starts_with("subscriptions.thread.")
        || method.starts_with("saved.")
        || matches!(
            method,
            "users.channelSections.list" | "blocks.actions" | "rtm.connect"
        )
}
