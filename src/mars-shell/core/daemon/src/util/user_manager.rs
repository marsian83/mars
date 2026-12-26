use futures_util::{Stream, StreamExt};
use serde::Serialize;
use thiserror::Error;
use tokio::sync::OnceCell;
use zbus::Connection;
use zbus::Proxy;
use zbus::message::Message;
use zbus::zvariant::DynamicType;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::Value;

use crate::util::objmgr;

pub const CORE_UNIT: &str = "mars-core.service";
const SERVICE: &str = "org.freedesktop.systemd1";
const PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const SERVICE_UNIT: &str = "org.freedesktop.systemd1.Service";
const UNIT: &str = "org.freedesktop.systemd1.Unit";
const ACTIVATING: &str = "activating";
const ACTIVE: &str = "active";
const NO_JOB: u32 = 0;
const FAIL_IF_TAKEN: &str = "fail";
const LASTS_UNTIL_REBOOT: bool = true;
const JOB_REMOVED: &str = "JobRemoved";
const JOB_DONE: &str = "done";
const REPLACE_QUEUED_JOBS: &str = "replace";
const KEEP_QUEUED_JOBS: &str = "fail";
const NO_SUCH_UNIT: &str = "org.freedesktop.systemd1.NoSuchUnit";
const UNIT_NEW: &str = "UnitNew";
const UNIT_REMOVED: &str = "UnitRemoved";

static SHARED: OnceCell<UserManager> = OnceCell::const_new();

#[derive(Debug, Error)]
pub enum JobError {
    #[error(transparent)]
    Bus(#[from] zbus::Error),
    #[error("starting {unit} ended as {result}")]
    JobEnded { unit: String, result: String },
    #[error("the user manager left before starting {0}")]
    ManagerGone(String),
}

type Properties<'value> = Vec<(&'static str, Value<'value>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    Now,
    AlreadyGone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitChange {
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

pub struct UserManager {
    proxy: Proxy<'static>,
}

impl UserManager {
    pub async fn connect() -> zbus::Result<UserManager> {
        let connection = Connection::session().await?;
        let proxy = objmgr::plain(&connection, SERVICE, PATH, MANAGER).await?;
        Ok(UserManager { proxy })
    }

    pub async fn shared() -> zbus::Result<&'static UserManager> {
        SHARED.get_or_try_init(UserManager::connect).await
    }

    pub async fn stop(&self, unit: &str) -> zbus::Result<Stopped> {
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

    pub async fn stopped(&self, unit: &str) -> Result<Stopped, JobError> {
        let stopping = self
            .job_ended(unit, "StopUnit", &(unit, REPLACE_QUEUED_JOBS))
            .await;
        match stopping {
            Ok(()) => Ok(Stopped::Now),
            Err(JobError::Bus(zbus::Error::MethodError(name, _, _)))
                if name.as_str() == NO_SUCH_UNIT =>
            {
                Ok(Stopped::AlreadyGone)
            }
            Err(error) => Err(error),
        }
    }

    pub async fn forget_failure(&self, unit: &str) -> zbus::Result<()> {
        let forgetting = self
            .proxy
            .call::<_, _, ()>("ResetFailedUnit", &(unit,))
            .await;
        match forgetting {
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == NO_SUCH_UNIT => Ok(()),
            forgotten => forgotten,
        }
    }

    pub async fn reload(&self) -> zbus::Result<()> {
        self.proxy.call::<_, _, ()>("Reload", &()).await
    }

    pub async fn ran(&self, unit: &str) -> Result<(), JobError> {
        self.job_ended(unit, "StartUnit", &(unit, KEEP_QUEUED_JOBS))
            .await
    }

    pub async fn start(&self, unit: &str) -> zbus::Result<()> {
        self.proxy
            .call::<_, _, OwnedObjectPath>("StartUnit", &(unit, REPLACE_QUEUED_JOBS))
            .await
            .map(drop)
    }

    pub async fn is_starting(&self, unit: &str) -> zbus::Result<bool> {
        let Some(loaded) = self.loaded(unit).await? else {
            return Ok(false);
        };
        let state: String = loaded.get_property("ActiveState").await?;
        Ok(state == ACTIVATING)
    }

    pub async fn runs_or_is_queued(&self, unit: &str) -> zbus::Result<bool> {
        let Some(loaded) = self.loaded(unit).await? else {
            return Ok(false);
        };
        let state: String = loaded.get_property("ActiveState").await?;
        let (job, _): (u32, OwnedObjectPath) = loaded.get_property("Job").await?;
        Ok(state == ACTIVE || state == ACTIVATING || job != NO_JOB)
    }

    async fn loaded(&self, unit: &str) -> zbus::Result<Option<Proxy<'static>>> {
        let path: OwnedObjectPath = match self.proxy.call("GetUnit", &(unit,)).await {
            Ok(path) => path,
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == NO_SUCH_UNIT => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        objmgr::plain(self.proxy.connection(), SERVICE, path.as_str(), UNIT)
            .await
            .map(Some)
    }

    pub async fn try_restart(&self, unit: &str) -> zbus::Result<()> {
        self.proxy
            .call::<_, _, OwnedObjectPath>("TryRestartUnit", &(unit, REPLACE_QUEUED_JOBS))
            .await
            .map(drop)
    }

    pub async fn set_properties(
        &self,
        unit: &str,
        properties: Vec<(&'static str, Value<'static>)>,
    ) -> zbus::Result<()> {
        self.proxy
            .call::<_, _, ()>("SetUnitProperties", &(unit, LASTS_UNTIL_REBOOT, properties))
            .await
    }

    pub async fn started_scope(
        &self,
        name: &str,
        properties: Properties<'_>,
    ) -> Result<(), JobError> {
        let no_auxiliary_units: Vec<(&str, Properties<'_>)> = Vec::new();
        let body = (name, FAIL_IF_TAKEN, properties, no_auxiliary_units);
        self.job_ended(name, "StartTransientUnit", &body).await
    }

    async fn job_ended<B>(&self, unit: &str, method: &str, body: &B) -> Result<(), JobError>
    where
        B: Serialize + DynamicType,
    {
        let mut removed_jobs = self.proxy.receive_signal(JOB_REMOVED).await?;
        let job: OwnedObjectPath = self.proxy.call(method, body).await?;
        while let Some(signal) = removed_jobs.next().await {
            let (_, removed, _, result): (u32, OwnedObjectPath, String, String) =
                signal.body().deserialize()?;
            if removed != job {
                continue;
            }
            if result == JOB_DONE {
                return Ok(());
            }
            return Err(JobError::JobEnded {
                unit: unit.to_string(),
                result,
            });
        }
        Err(JobError::ManagerGone(unit.to_string()))
    }

    pub async fn start_scope(&self, name: &str, slice: &str, pids: &[u32]) -> zbus::Result<()> {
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

    pub async fn unit_changes(&self) -> zbus::Result<impl Stream<Item = UnitChange> + use<>> {
        let signals = self.proxy.receive_all_signals().await?;
        self.proxy.call::<_, _, ()>("Subscribe", &()).await?;
        Ok(signals.filter_map(|signal| std::future::ready(UnitChange::of(&signal))))
    }

    pub async fn main_pid(&self, unit: &str) -> zbus::Result<u32> {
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

    pub async fn first_process_of(&self, unit: &str) -> zbus::Result<Option<u32>> {
        let processes: Vec<(String, u32, String)> =
            self.proxy.call("GetUnitProcesses", &(unit,)).await?;
        Ok(processes.into_iter().map(|(_, pid, _)| pid).next())
    }
}
