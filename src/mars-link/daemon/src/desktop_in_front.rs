use std::ops::Range;
use std::time::Duration;

use futures_lite::StreamExt;
use tokio::sync::watch;
use tokio::time;
use zbus::Connection;
use zbus::Proxy;
use zbus::fdo::PropertiesChangedStream;
use zbus::fdo::PropertiesProxy;
use zbus::proxy::CacheProperties;
use zbus::zvariant::OwnedObjectPath;

const LOGIND: &str = "org.freedesktop.login1";
const SEAT_PATH: &str = "/org/freedesktop/login1/seat/seat0";
const SEAT: &str = "org.freedesktop.login1.Seat";
const SESSION: &str = "org.freedesktop.login1.Session";
const PEOPLE_UIDS: Range<u32> = 1000..60000;
const DESKTOP_TYPES: [&str; 2] = ["wayland", "x11"];
const TRIES_AGAIN_AFTER: Duration = Duration::from_secs(5);

#[derive(Debug)]
struct Shown {
    uid: u32,
    session_type: String,
}

impl Shown {
    fn desktop_of(&self) -> Option<u32> {
        (PEOPLE_UIDS.contains(&self.uid) && DESKTOP_TYPES.contains(&self.session_type.as_str()))
            .then_some(self.uid)
    }
}

pub(crate) fn watch(system: Option<Connection>) -> watch::Receiver<bool> {
    let Some(system) = system else {
        let (always, in_front) = watch::channel(true);
        tokio::spawn(async move { always.closed().await });
        return in_front;
    };
    let (sender, in_front) = watch::channel(false);
    tokio::spawn(follow(system, sender));
    in_front
}

async fn follow(system: Connection, sender: watch::Sender<bool>) {
    let mut front = true;
    loop {
        if let Err(error) = follow_seat(&system, &sender, &mut front).await {
            log::info!("whose desktop is in front couldn't be read: {error}");
        }
        tell(&sender, front);
        time::sleep(TRIES_AGAIN_AFTER).await;
    }
}

async fn follow_seat(
    system: &Connection,
    sender: &watch::Sender<bool>,
    front: &mut bool,
) -> zbus::Result<()> {
    let mut changes = seat_changes(system).await?;
    let my_uid = rustix::process::getuid().as_raw();
    loop {
        *front = in_front(shown(system).await?.as_ref(), my_uid, *front);
        tell(sender, *front);
        if changes.next().await.is_none() {
            return Err(zbus::Error::Failure("the system bus hung up".into()));
        }
    }
}

fn tell(sender: &watch::Sender<bool>, front: bool) {
    sender.send_if_modified(|told| std::mem::replace(told, front) != front);
}

fn in_front(shown: Option<&Shown>, my_uid: u32, was_in_front: bool) -> bool {
    shown
        .and_then(Shown::desktop_of)
        .map_or(was_in_front, |uid| uid == my_uid)
}

async fn seat_changes(system: &Connection) -> zbus::Result<PropertiesChangedStream> {
    PropertiesProxy::builder(system)
        .destination(LOGIND)?
        .path(SEAT_PATH)?
        .cache_properties(CacheProperties::No)
        .build()
        .await?
        .receive_properties_changed()
        .await
}

async fn shown(system: &Connection) -> zbus::Result<Option<Shown>> {
    let seat = plain(system, SEAT_PATH, SEAT).await?;
    let (id, path): (String, OwnedObjectPath) = seat.get_property("ActiveSession").await?;
    if id.is_empty() {
        return Ok(None);
    }
    let session = plain(system, path.as_str(), SESSION).await?;
    let (uid, _): (u32, OwnedObjectPath) = session.get_property("User").await?;
    let session_type = session.get_property("Type").await?;
    Ok(Some(Shown { uid, session_type }))
}

async fn plain<'a>(
    system: &Connection,
    path: &'a str,
    interface: &'static str,
) -> zbus::Result<Proxy<'a>> {
    zbus::proxy::Builder::new(system)
        .destination(LOGIND)?
        .path(path)?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(uid: u32, session_type: &str) -> Shown {
        Shown {
            uid,
            session_type: session_type.into(),
        }
    }

    #[test]
    fn the_person_whose_desktop_shows_is_in_front() {
        for was_in_front in [false, true] {
            for (uid, session_type, front) in [
                (1000, "wayland", true),
                (1001, "wayland", false),
                (1001, "x11", false),
            ] {
                let shown = shown(uid, session_type);
                assert_eq!(
                    in_front(Some(&shown), 1000, was_in_front),
                    front,
                    "{shown:?}"
                );
            }
        }
    }

    #[test]
    fn no_desktop_showing_leaves_it_as_it_was() {
        for was_in_front in [false, true] {
            assert_eq!(in_front(None, 1000, was_in_front), was_in_front);
            for (uid, session_type) in [(1000, "tty"), (1001, "tty"), (0, "tty"), (970, "wayland")]
            {
                let shown = shown(uid, session_type);
                assert_eq!(
                    in_front(Some(&shown), 1000, was_in_front),
                    was_in_front,
                    "{shown:?}"
                );
            }
        }
    }
}
