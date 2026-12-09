use futures_util::{Stream, StreamExt};
use thiserror::Error;
use tokio::sync::OnceCell;
use zbus::Connection;
use zbus::Proxy;
use zbus::message::Message;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::Value;

use crate::util::objmgr;

const SERVICE: &str = "org.freedesktop.systemd1";
const PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const SERVICE_UNIT: &str = "org.freedesktop.systemd1.Service";
const FAIL_IF_TAKEN: &str = "fail";
const LASTS_UNTIL_REBOOT: bool = true;
const JOB_REMOVED: &str = "JobRemoved";
const JOB_DONE: &str = "done";
const REPLACE_QUEUED_JOBS: &str = "replace";
const NO_SUCH_UNIT: &str = "org.freedesktop.systemd1.NoSuchUnit";
const UNIT_NEW: &str = "UnitNew";
const UNIT_REMOVED: &str = "UnitRemoved";

static SHARED: OnceCell<UserManager> = OnceCell::const_new();

#[derive(Debug, Error)]
pub(crate) enum ScopeError {
    #[error(transparent)]
    Bus(#[from] zbus::Error),
    #[error("starting {unit} ended as {result}")]
    JobEnded { unit: String, result: String },
    #[error("the user manager left before starting {0}")]
    ManagerGone(String),
}

type Properties<'value> = Vec<(&'static str, Value<'value>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stopped {
    Now,
    AlreadyGone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UnitChange {
    New(String),
    JobEnded { unit: String, done: bool },
    Removed(String),
}

impl UnitChange {
    fn of(signal: &Message) -> Option<UnitChange> {
        let header = signal.header();
        let body = signal.body();
        match header.member()?.as_str() {
            UNIT_NEW => {
                let (unit, _): (String, OwnedObjectPath) = body.deserialize().ok()?;
                Some(UnitChange::New(unit))
            }
            UNIT_REMOVED => {
                let (unit, _): (String, OwnedObjectPath) = body.deserialize().ok()?;
                Some(UnitChange::Removed(unit))
            }
            JOB_REMOVED => {
                let (_, _, unit, result): (u32, OwnedObjectPath, String, String) =
                    body.deserialize().ok()?;
                Some(UnitChange::JobEnded {
                    unit,
                    done: result == JOB_DONE,
                })
            }
            _ => None,
        }
    }
}

pub(crate) struct UserManager {
    proxy: Proxy<'static>,
}

impl UserManager {
    pub(crate) async fn connect() -> zbus::Result<UserManager> {
        let connection = Connection::session().await?;
        let proxy = objmgr::plain(&connection, SERVICE, PATH, MANAGER).await?;
        Ok(UserManager { proxy })
    }

    pub(crate) async fn shared() -> zbus::Result<&'static UserManager> {
        SHARED.get_or_try_init(UserManager::connect).await
    }

    pub(crate) async fn stop(&self, unit: &str) -> zbus::Result<Stopped> {
        let stopping = self
            .proxy
            .call::<_, _, OwnedObjectPath>("StopUnit", &(unit, REPLACE_QUEUED_JOBS))
            .await;
        match stopping {
            Ok(_job) => Ok(Stopped::Now),
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == NO_SUCH_UNIT => {
                Ok(Stopped::AlreadyGone)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn reload(&self) -> zbus::Result<()> {
        self.proxy.call::<_, _, ()>("Reload", &()).await
    }

    pub(crate) async fn try_restart(&self, unit: &str) -> zbus::Result<()> {
        self.proxy
            .call::<_, _, OwnedObjectPath>("TryRestartUnit", &(unit, REPLACE_QUEUED_JOBS))
            .await
            .map(drop)
    }

    pub(crate) async fn set_properties(
        &self,
        unit: &str,
        properties: Vec<(&'static str, Value<'static>)>,
    ) -> zbus::Result<()> {
        self.proxy
            .call::<_, _, ()>("SetUnitProperties", &(unit, LASTS_UNTIL_REBOOT, properties))
            .await
    }

    pub(crate) async fn started_scope(
        &self,
        name: &str,
        properties: Properties<'_>,
    ) -> Result<(), ScopeError> {
        let mut removed_jobs = self.proxy.receive_signal(JOB_REMOVED).await?;
        let no_auxiliary_units: Vec<(&str, Properties<'_>)> = Vec::new();
        let body = (name, FAIL_IF_TAKEN, properties, no_auxiliary_units);
        let job: OwnedObjectPath = self.proxy.call("StartTransientUnit", &body).await?;
        while let Some(signal) = removed_jobs.next().await {
            let (_, removed, _, result): (u32, OwnedObjectPath, String, String) =
                signal.body().deserialize()?;
            if removed != job {
                continue;
            }
            if result == JOB_DONE {
                return Ok(());
            }
            return Err(ScopeError::JobEnded {
                unit: name.to_string(),
                result,
            });
        }
        Err(ScopeError::ManagerGone(name.to_string()))
    }

    pub(crate) async fn start_scope(
        &self,
        name: &str,
        slice: &str,
        pids: &[u32],
    ) -> zbus::Result<()> {
        let properties = vec![
            ("Slice", Value::from(slice)),
            ("PIDs", Value::from(pids.to_vec())),
        ];
        let no_auxiliary_units: Vec<(&str, Vec<(&str, Value)>)> = Vec::new();
        let body = (name, FAIL_IF_TAKEN, properties, no_auxiliary_units);
        self.proxy
            .call::<_, _, OwnedObjectPath>("StartTransientUnit", &body)
            .await?;
        Ok(())
    }

    pub(crate) async fn unit_changes(
        &self,
    ) -> zbus::Result<impl Stream<Item = UnitChange> + use<>> {
        let signals = self.proxy.receive_all_signals().await?;
        self.proxy.call::<_, _, ()>("Subscribe", &()).await?;
        Ok(signals.filter_map(|signal| std::future::ready(UnitChange::of(&signal))))
    }

    pub(crate) async fn main_pid(&self, unit: &str) -> zbus::Result<u32> {
        let path: OwnedObjectPath = self.proxy.call("GetUnit", &(unit,)).await?;
        let service = objmgr::plain(
            self.proxy.connection(),
            SERVICE,
            path.as_str(),
            SERVICE_UNIT,
        )
        .await?;
        service.get_property("MainPID").await
    }

    pub(crate) async fn first_process_of(&self, unit: &str) -> zbus::Result<Option<u32>> {
        let processes: Vec<(String, u32, String)> =
            self.proxy.call("GetUnitProcesses", &(unit,)).await?;
        Ok(processes.into_iter().map(|(_, pid, _)| pid).next())
    }
}
