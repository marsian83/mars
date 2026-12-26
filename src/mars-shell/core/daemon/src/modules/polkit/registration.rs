use std::collections::HashMap;
use std::env;
use std::time::Duration;

use thiserror::Error;
use tokio::time;
use zbus::Connection;
use zbus::zvariant::Value as ZValue;

use super::agent::AGENT_PATH;
use crate::util::login_session::LoginSession;
use crate::util::objmgr;

pub(super) const POLKITD: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
const ANSWER_WITHIN: Duration = Duration::from_secs(25);
const FALLBACK_LOCALE: &str = "C";

#[derive(Debug, Error)]
pub(super) enum RegisterError {
    #[error("no login session for this user: {0}")]
    NoSession(zbus::Error),
    #[error("{0}")]
    Refused(zbus::Error),
    #[error("polkitd didn't answer within {} s", ANSWER_WITHIN.as_secs())]
    TimedOut,
}

pub(super) async fn register(conn: &Connection) -> Result<(), RegisterError> {
    let session = time::timeout(ANSWER_WITHIN, LoginSession::own(conn))
        .await
        .map_err(|_| RegisterError::TimedOut)?
        .map_err(RegisterError::NoSession)?;
    let subject_details = HashMap::from([("session-id", ZValue::from(session.id.as_str()))]);
    let subject = ("unix-session", subject_details);
    let authority = objmgr::plain(conn, POLKITD, AUTHORITY_PATH, AUTHORITY)
        .await
        .map_err(RegisterError::Refused)?;
    let body = (subject, locale(), AGENT_PATH);
    let registering = authority.call::<_, _, ()>("RegisterAuthenticationAgent", &body);
    time::timeout(ANSWER_WITHIN, registering)
        .await
        .map_err(|_| RegisterError::TimedOut)?
        .map_err(RegisterError::Refused)
}

fn locale() -> String {
    ["LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_else(|| FALLBACK_LOCALE.into())
}
