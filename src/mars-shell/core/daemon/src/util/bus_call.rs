use std::time::Duration;

use serde::de::DeserializeOwned;
use thiserror::Error;
use tokio::time;
use zbus::Connection;
use zbus::proxy::MethodFlags;
use zbus::zvariant::{DynamicType, Type, Value};

use super::objmgr::{self, PROPERTIES};
use crate::mailbox::CmdError;

const FAILED: &str = "failed";
const DENIED: [&str; 4] = [
    "AccessDenied",
    "InteractiveAuthorizationRequired",
    "PermissionDenied",
    "NotAuthorized",
];
const NOT_RUNNING: [&str; 2] = ["ServiceUnknown", "NameHasNoOwner"];

#[derive(Debug, Error)]
pub enum CallError {
    #[error("{text}")]
    Remote { name: String, text: String },
    #[error("no answer within {} s", .0.as_secs())]
    TimedOut(Duration),
    #[error("Permission denied")]
    NotPermitted,
    #[error("No password was entered in time")]
    PasswordNotEntered,
    #[error("{0}")]
    Bus(zbus::Error),
}

impl CallError {
    #[must_use]
    pub fn short_name(&self) -> &str {
        match self {
            CallError::Remote { name, .. } => name.rsplit('.').next().unwrap_or_default(),
            CallError::TimedOut(_)
            | CallError::NotPermitted
            | CallError::PasswordNotEntered
            | CallError::Bus(_) => "",
        }
    }

    #[must_use]
    pub fn is_denied(&self) -> bool {
        matches!(
            self,
            CallError::NotPermitted | CallError::PasswordNotEntered
        ) || DENIED.contains(&self.short_name())
    }

    #[must_use]
    pub fn is_not_running(&self) -> bool {
        NOT_RUNNING.contains(&self.short_name())
    }
}

impl From<&CallError> for CmdError {
    fn from(error: &CallError) -> CmdError {
        if error.is_denied() {
            CmdError::denied(error.to_string())
        } else {
            CmdError::new(FAILED, error.to_string())
        }
    }
}

impl From<zbus::Error> for CallError {
    fn from(error: zbus::Error) -> CallError {
        match error {
            zbus::Error::MethodError(name, text, _) => CallError::Remote {
                text: text.unwrap_or_else(|| name.to_string()),
                name: name.to_string(),
            },
            other => CallError::Bus(other),
        }
    }
}

pub struct Target<'a> {
    pub service: &'a str,
    pub path: &'a str,
    pub interface: &'a str,
}

#[derive(Clone, Copy)]
enum ServiceStart {
    Never,
    WhenNotRunning,
}

#[derive(Clone, Copy)]
enum PasswordAsk {
    Never,
    Allowed,
}

pub struct Call<'a> {
    method: &'a str,
    within: Duration,
    start: ServiceStart,
    password: PasswordAsk,
}

impl Call<'_> {
    #[must_use]
    pub fn may_ask_password(method: &str, within: Duration) -> Call<'_> {
        Call {
            method,
            within,
            start: ServiceStart::WhenNotRunning,
            password: PasswordAsk::Allowed,
        }
    }

    #[must_use]
    pub fn never_starting(method: &str, within: Duration) -> Call<'_> {
        Call {
            method,
            within,
            start: ServiceStart::Never,
            password: PasswordAsk::Never,
        }
    }
}

pub async fn answered<B, R>(
    connection: &Connection,
    target: &Target<'_>,
    call: &Call<'_>,
    body: &B,
) -> Result<R, CallError>
where
    B: serde::Serialize + DynamicType,
    R: DeserializeOwned + Type,
{
    let proxy = objmgr::plain(connection, target.service, target.path, target.interface).await?;
    let flags = [
        matches!(call.start, ServiceStart::Never).then_some(MethodFlags::NoAutoStart),
        matches!(call.password, PasswordAsk::Allowed).then_some(MethodFlags::AllowInteractiveAuth),
    ];
    let answer =
        proxy.call_with_flags::<_, B, R>(call.method, flags.into_iter().flatten().collect(), body);
    let reply = time::timeout(call.within, answer)
        .await
        .map_err(|_| CallError::TimedOut(call.within))??;
    Ok(reply.expect("a call without NoReplyExpected always waits for its reply"))
}

pub async fn call<B>(
    connection: &Connection,
    target: &Target<'_>,
    method: &str,
    body: &B,
    within: Duration,
) -> Result<(), CallError>
where
    B: serde::Serialize + DynamicType,
{
    answered(
        connection,
        target,
        &Call::never_starting(method, within),
        body,
    )
    .await
}

pub async fn call_starting_service<B>(
    connection: &Connection,
    target: &Target<'_>,
    method: &str,
    body: &B,
    within: Duration,
) -> Result<(), CallError>
where
    B: serde::Serialize + DynamicType,
{
    let call = Call {
        method,
        within,
        start: ServiceStart::WhenNotRunning,
        password: PasswordAsk::Never,
    };
    answered(connection, target, &call, body).await
}

pub async fn set_flag(
    connection: &Connection,
    target: &Target<'_>,
    name: &str,
    on: bool,
    within: Duration,
) -> Result<(), CallError> {
    let properties = Target {
        service: target.service,
        path: target.path,
        interface: PROPERTIES,
    };
    let body = (target.interface, name, Value::from(on));
    call(connection, &properties, "Set", &body, within).await
}
