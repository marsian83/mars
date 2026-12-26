use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::watch;
use tokio::time;
use zbus::Connection;
use zbus::MatchRule;
use zbus::MessageStream;
use zbus::message::Type as MessageType;
use zbus::zvariant::OwnedObjectPath;

use super::used;
use crate::util::login_session::LOGIND;
use crate::util::login_session::LoginSession;
use crate::util::login_session::SESSION;
use crate::util::objmgr;
use crate::util::people::PEOPLE_UIDS;

const SEAT_PATH: &str = "/org/freedesktop/login1/seat/seat0";
const SEAT: &str = "org.freedesktop.login1.Seat";
const DESKTOP_TYPES: [&str; 2] = ["wayland", "x11"];
const TRIES_AGAIN_AFTER: Duration = Duration::from_secs(5);
const QUEUED_SIGNALS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
struct InFront {
    uid: u32,
    session_type: String,
}

impl InFront {
    fn desktop_of(&self) -> Option<u32> {
        (PEOPLE_UIDS.contains(&self.uid) && DESKTOP_TYPES.contains(&self.session_type.as_str()))
            .then_some(self.uid)
    }
}

fn puts_behind(front: Option<&InFront>, my_uid: u32, was_behind: bool) -> bool {
    front
        .and_then(InFront::desktop_of)
        .map_or(was_behind, |uid| uid != my_uid)
}

async fn in_front(connection: &Connection) -> zbus::Result<Option<InFront>> {
    let seat = objmgr::plain(connection, LOGIND, SEAT_PATH, SEAT).await?;
    let (id, path): (String, OwnedObjectPath) = seat.get_property("ActiveSession").await?;
    if id.is_empty() {
        return Ok(None);
    }
    let session = objmgr::plain(connection, LOGIND, path.as_str(), SESSION).await?;
    let (uid, _): (u32, OwnedObjectPath) = session.get_property("User").await?;
    let session_type = session.get_property("Type").await?;
    Ok(Some(InFront { uid, session_type }))
}

async fn seat_changes(connection: &Connection) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(LOGIND)?
        .path(SEAT_PATH)?
        .interface(objmgr::PROPERTIES)?
        .member("PropertiesChanged")?
        .build();
    MessageStream::for_match_rule(rule, connection, Some(QUEUED_SIGNALS)).await
}

pub(super) async fn follow(mut behind: impl FnMut(bool)) -> zbus::Result<()> {
    let connection = objmgr::system_bus().await?;
    let mut changes = seat_changes(&connection).await?;
    let my_uid = rustix::process::getuid().as_raw();
    let mut is_behind = false;
    loop {
        let look_again_after = match in_front(&connection).await {
            Ok(front) => {
                is_behind = puts_behind(front.as_ref(), my_uid, is_behind);
                behind(is_behind);
                None
            }
            Err(error) => {
                log::info!("session: whose desktop is in front: {error}");
                Some(TRIES_AGAIN_AFTER)
            }
        };
        if !changed_within(&mut changes, look_again_after).await {
            return Err(zbus::Error::Failure("the system bus hung up".into()));
        }
    }
}

async fn changed_within(changes: &mut MessageStream, due: Option<Duration>) -> bool {
    match due {
        Some(due) => time::timeout(due, changes.next())
            .await
            .map_or(true, |change| change.is_some()),
        None => changes.next().await.is_some(),
    }
}

pub(super) async fn tell_locked(mut locked: watch::Receiver<Option<bool>>) {
    loop {
        let now = *locked.borrow_and_update();
        let mut again = false;
        if let Some(now) = now {
            match set_locked_hint(now).await {
                Ok(()) if !now => used::told().await,
                Ok(()) => {}
                Err(error) => {
                    log::warn!("session: telling logind the screen is locked ({now}): {error}");
                    again = true;
                }
            }
        }
        if !changed_or_due(&mut locked, again.then_some(TRIES_AGAIN_AFTER)).await {
            return;
        }
    }
}

pub(super) async fn changed_or_due<T>(
    told: &mut watch::Receiver<T>,
    due: Option<Duration>,
) -> bool {
    match due {
        Some(due) => time::timeout(due, told.changed())
            .await
            .map_or(true, |changed| changed.is_ok()),
        None => told.changed().await.is_ok(),
    }
}

async fn set_locked_hint(locked: bool) -> zbus::Result<()> {
    let connection = objmgr::system_bus().await?;
    let own = LoginSession::own(&connection).await?;
    objmgr::plain(&connection, LOGIND, own.path.as_str(), SESSION)
        .await?
        .call("SetLockedHint", &(locked,))
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(uid: u32, session_type: &str) -> InFront {
        InFront {
            uid,
            session_type: session_type.into(),
        }
    }

    #[test]
    fn another_persons_desktop_puts_this_one_behind_and_its_own_ends_it() {
        for was_behind in [false, true] {
            for (uid, session_type, behind) in [
                (1001, "wayland", true),
                (1001, "x11", true),
                (1000, "wayland", false),
            ] {
                let front = front(uid, session_type);
                assert_eq!(
                    puts_behind(Some(&front), 1000, was_behind),
                    behind,
                    "{front:?}"
                );
            }
        }
    }

    #[test]
    fn no_desktop_in_front_leaves_it_as_it_was() {
        for was_behind in [false, true] {
            assert_eq!(puts_behind(None, 1000, was_behind), was_behind);
            for (uid, session_type) in [(1000, "tty"), (1001, "tty"), (0, "tty"), (970, "wayland")]
            {
                let front = front(uid, session_type);
                assert_eq!(
                    puts_behind(Some(&front), 1000, was_behind),
                    was_behind,
                    "{front:?}"
                );
            }
        }
    }
}
