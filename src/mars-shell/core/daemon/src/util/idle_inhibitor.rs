use std::os::fd::OwnedFd;
use std::time::Duration;

use tokio::time;
use zbus::zvariant::OwnedFd as BusFd;

use super::behind::SESSION_TOPIC;
use super::behind::is_behind;
use super::jobs::StopOnDrop;
use super::login_session::LOGIND;
use super::login_session::LOGIND_PATH;
use super::login_session::MANAGER;
use super::objmgr;
use crate::hub::Follower;
use crate::hub::Hub;

const WHAT: &str = "idle";
const WHO: &str = "mars-shell";
const MODE: &str = "block";
const TRIES_AGAIN_AFTER: Duration = Duration::from_secs(5);

pub struct IdleInhibitor {
    _held_until_dropped: StopOnDrop,
}

impl IdleInhibitor {
    pub async fn take(hub: &Hub, why: &'static str) -> zbus::Result<IdleInhibitor> {
        let session = hub.follow(&[SESSION_TOPIC]);
        let held = if is_behind(hub) {
            None
        } else {
            Some(inhibited(why).await?)
        };
        let mut holding = StopOnDrop::default();
        let held_in_front = hold_in_front(hub.clone(), session, why, held);
        holding.owns(tokio::spawn(held_in_front).abort_handle());
        Ok(IdleInhibitor {
            _held_until_dropped: holding,
        })
    }
}

async fn hold_in_front(
    hub: Hub,
    mut session: Follower,
    why: &'static str,
    mut held: Option<OwnedFd>,
) {
    loop {
        if is_behind(&hub) {
            held = None;
        } else if held.is_none() {
            match inhibited(why).await {
                Ok(inhibitor) => held = Some(inhibitor),
                Err(error) => {
                    log::warn!("idle: {why}, but the screen may go dark: {error}");
                    drop(time::timeout(TRIES_AGAIN_AFTER, session.changed_topics()).await);
                    continue;
                }
            }
        }
        if session.changed_topics().await.is_empty() {
            return;
        }
    }
}

async fn inhibited(why: &str) -> zbus::Result<OwnedFd> {
    let connection = objmgr::system_bus().await?;
    let reply = connection
        .call_method(
            Some(LOGIND),
            LOGIND_PATH,
            Some(MANAGER),
            "Inhibit",
            &(WHAT, WHO, why, MODE),
        )
        .await?;
    let held: BusFd = reply.body().deserialize()?;
    Ok(held.into())
}
