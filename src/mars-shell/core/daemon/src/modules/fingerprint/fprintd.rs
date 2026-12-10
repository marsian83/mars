use std::collections::HashMap;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::Serialize;
use tokio::time;
use zbus::Connection;
use zbus::MatchRule;
use zbus::Message;
use zbus::MessageStream;
use zbus::match_rule::Builder as MatchRuleBuilder;
use zbus::message::Type as MessageType;
use zbus::proxy::MethodFlags;
use zbus::zvariant::DynamicType;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;

use super::refusals;
use crate::mailbox::CmdError;
use crate::util::bus_call::CallError;
use crate::util::name_owner::{self, Watched};
use crate::util::objmgr::{self, PROPERTIES};

pub(super) const FPRINT: &str = "net.reactivated.Fprint";
const MANAGER_PATH: &str = "/net/reactivated/Fprint/Manager";
const MANAGER: &str = "net.reactivated.Fprint.Manager";
const DEVICE: &str = "net.reactivated.Fprint.Device";
const CURRENT_USER: &str = "";
const CALL_LIMIT: Duration = Duration::from_secs(10);
const QUEUED_SIGNALS: usize = 16;
const NO_DEVICE: &str = "NoSuchDevice";
const NO_PRINTS: &str = "NoEnrolledPrints";
const NOT_INSTALLED: [&str; 2] = ["ServiceUnknown", "NameHasNoOwner"];
const IN_USE: &str = "AlreadyInUse";
const SCAN_TYPE: &str = "scan-type";
const ENROLL_STAGES: &str = "num-enroll-stages";
const FINGER_PRESENT: &str = "finger-present";
const PROPERTIES_CHANGED: &str = "PropertiesChanged";
pub(super) const VERIFY_STATUS: &str = "VerifyStatus";
pub(super) const ENROLL_STATUS: &str = "EnrollStatus";

pub(super) enum Presence {
    Ready(Device),
    NoDriver,
    NotInstalled,
}

pub(super) struct Device {
    connection: Connection,
    proxy: zbus::Proxy<'static>,
}

pub(super) struct Listening {
    pub(super) statuses: MessageStream,
    pub(super) presence: MessageStream,
    pub(super) departures: MessageStream,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Answer(NonZeroU32);

impl Answer {
    #[must_use]
    pub(super) fn came_before(self, message: &Message) -> bool {
        message.primary_header().serial_num() > self.0
    }
}

pub(super) struct Status {
    pub(super) result: String,
    pub(super) done: bool,
}

#[must_use]
pub(super) fn is_in_use(error: &CallError) -> bool {
    error.short_name() == IN_USE
}

pub(super) async fn device(connection: &Connection) -> Result<Presence, CallError> {
    let manager = objmgr::plain(connection, FPRINT, MANAGER_PATH, MANAGER).await?;
    let asked = manager.call::<_, _, OwnedObjectPath>("GetDefaultDevice", &());
    let path = match time::timeout(CALL_LIMIT, asked).await {
        Err(_) => return Err(CallError::TimedOut(CALL_LIMIT)),
        Ok(Err(error)) => {
            let error = CallError::from(error);
            if error.short_name() == NO_DEVICE {
                return Ok(Presence::NoDriver);
            }
            if NOT_INSTALLED.contains(&error.short_name()) {
                return Ok(Presence::NotInstalled);
            }
            return Err(error);
        }
        Ok(Ok(path)) => path,
    };
    let proxy = objmgr::plain(connection, FPRINT, path.as_str(), DEVICE).await?;
    Ok(Presence::Ready(Device {
        connection: connection.clone(),
        proxy,
    }))
}

pub(super) async fn wake() {
    if let Err(error) = send_wake().await {
        log::info!("fingerprint: fprintd wasn't woken ahead of its first use ({error})");
    }
}

async fn send_wake() -> zbus::Result<()> {
    let connection = objmgr::system_bus().await?;
    let manager = objmgr::plain(&connection, FPRINT, MANAGER_PATH, MANAGER).await?;
    manager.call_noreply("GetDefaultDevice", &()).await
}

pub(super) async fn serves_a_device() -> bool {
    let connection = match objmgr::system_bus().await {
        Ok(connection) => connection,
        Err(error) => {
            log::info!("fingerprint: no system bus to ask fprintd for a reader ({error})");
            return false;
        }
    };
    match device(&connection).await {
        Ok(Presence::Ready(_)) => true,
        Ok(Presence::NoDriver | Presence::NotInstalled) => false,
        Err(error) => {
            log::info!("fingerprint: fprintd named no reader: {error}");
            false
        }
    }
}

impl Device {
    pub(super) async fn acquire() -> Result<Device, CmdError> {
        let connection = objmgr::system_bus()
            .await
            .map_err(|error| refusals::no_bus(&error))?;
        match device(&connection)
            .await
            .map_err(|error| refusals::failed(&error))?
        {
            Presence::Ready(device) => Ok(device),
            Presence::NoDriver => Err(refusals::unavailable(refusals::NO_DRIVER)),
            Presence::NotInstalled => Err(refusals::unavailable(refusals::NOT_INSTALLED)),
        }
    }

    pub(super) async fn call(
        &self,
        method: &str,
        body: &(impl Serialize + DynamicType),
    ) -> Result<(), CallError> {
        let answer = self.proxy.call::<_, _, ()>(method, body);
        time::timeout(CALL_LIMIT, answer)
            .await
            .map_err(|_| CallError::TimedOut(CALL_LIMIT))?
            .map_err(CallError::from)
    }

    pub(super) async fn answered(
        &self,
        method: &str,
        body: &(impl Serialize + DynamicType),
    ) -> Result<Answer, CallError> {
        let answer = self.proxy.call_method(method, body);
        let reply = time::timeout(CALL_LIMIT, answer)
            .await
            .map_err(|_| CallError::TimedOut(CALL_LIMIT))??;
        Ok(Answer(reply.primary_header().serial_num()))
    }

    pub(super) async fn asking_password(
        &self,
        method: &str,
        body: &(impl Serialize + DynamicType),
    ) -> Result<(), CallError> {
        self.proxy
            .call_with_flags::<_, _, ()>(method, MethodFlags::AllowInteractiveAuth.into(), body)
            .await?;
        Ok(())
    }

    pub(super) async fn claim(&self) -> Result<(), CallError> {
        self.call("Claim", &(CURRENT_USER,)).await
    }

    pub(super) async fn enrolled(&self) -> Result<Vec<String>, CallError> {
        let listed = self
            .proxy
            .call::<_, _, Vec<String>>("ListEnrolledFingers", &(CURRENT_USER,));
        match time::timeout(CALL_LIMIT, listed).await {
            Err(_) => Err(CallError::TimedOut(CALL_LIMIT)),
            Ok(Ok(slots)) => Ok(slots),
            Ok(Err(error)) => {
                let error = CallError::from(error);
                if error.short_name() == NO_PRINTS {
                    return Ok(Vec::new());
                }
                Err(error)
            }
        }
    }

    pub(super) async fn scan_type(&self) -> Result<String, CallError> {
        let asked = self.proxy.get_property::<String>(SCAN_TYPE);
        time::timeout(CALL_LIMIT, asked)
            .await
            .map_err(|_| CallError::TimedOut(CALL_LIMIT))?
            .map_err(CallError::from)
    }

    pub(super) async fn enroll_touches(&self) -> Option<u32> {
        let asked = self.proxy.get_property::<i32>(ENROLL_STAGES);
        let stages = time::timeout(CALL_LIMIT, asked).await.ok()?.ok()?;
        u32::try_from(stages).ok().filter(|touches| *touches > 0)
    }

    pub(super) async fn call_quietly(&self, method: &str) {
        if let Err(error) = self.call(method, &()).await {
            log::debug!("fingerprint: fprintd {method}: {error}");
        }
    }

    pub(super) async fn listen(&self, member: &'static str) -> zbus::Result<Listening> {
        Ok(Listening {
            statuses: self.statuses(member).await?,
            presence: self.presence_changes().await?,
            departures: owner_changes(&self.connection).await?,
        })
    }

    async fn statuses(&self, member: &'static str) -> zbus::Result<MessageStream> {
        let rule = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(FPRINT)?
            .interface(DEVICE)?
            .member(member)?
            .path(self.proxy.path().to_string())
            .map(MatchRuleBuilder::build)?;
        MessageStream::for_match_rule(rule, &self.connection, Some(QUEUED_SIGNALS)).await
    }

    async fn presence_changes(&self) -> zbus::Result<MessageStream> {
        let rule = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(FPRINT)?
            .interface(PROPERTIES)?
            .member(PROPERTIES_CHANGED)?
            .path(self.proxy.path().to_string())
            .map(MatchRuleBuilder::build)?;
        MessageStream::for_match_rule(rule, &self.connection, Some(QUEUED_SIGNALS)).await
    }
}

pub(super) async fn owner_changes(connection: &Connection) -> zbus::Result<MessageStream> {
    name_owner::stream(connection, Watched::Name(FPRINT), QUEUED_SIGNALS).await
}

#[must_use]
pub(super) fn status_in(message: &Message) -> Option<Status> {
    let (result, done) = message.body().deserialize::<(String, bool)>().ok()?;
    Some(Status { result, done })
}

#[must_use]
pub(super) fn finger_present_in(message: &Message) -> Option<bool> {
    let (_interface, changed, _invalidated) = message
        .body()
        .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
        .ok()?;
    bool::try_from(changed.get(FINGER_PRESENT)?).ok()
}

#[must_use]
pub(super) fn is_departure(message: &Message) -> bool {
    matches!(
        name_owner::changed(message),
        Some(name_owner::Change::Vanished)
    )
}
