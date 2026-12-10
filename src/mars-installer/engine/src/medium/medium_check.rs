use std::collections::HashMap;
use std::future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::Context;
use mars_image_writer::MediumError;
use serde::Deserialize;
use serde::Serialize;
use tokio::time;
use tokio::time::Instant;
use zbus::Connection;
use zbus::export::futures_core::Stream;
use zbus::fdo::PropertiesChangedStream;
use zbus::fdo::PropertiesProxy;
use zbus::names::InterfaceName;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;
use zbus::zvariant::Value;

use crate::result_file;
use crate::result_file::ResultFileError;

pub const RESULT_FILE: &str = "medium.json";
const RELEASE_PUB: &str = include_str!("../../../release.pub");
const COMMENT_MARK: &str = "untrusted comment:";
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(2);
const CHECK_DEADLINE: Duration = Duration::from_mins(30);
const VERIFY_UNIT: &str = "mars-medium-verify.service";
const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const UNIT: &str = "org.freedesktop.systemd1.Unit";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MediumResult {
    Passed {
        files: usize,
        bytes: u64,
    },
    Failed {
        fault: MediumFault,
        path: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediumFault {
    NoReleaseKey,
    BadReleaseKey,
    BadSignature,
    BadManifest,
    Missing,
    WrongSize,
    Damaged,
    Unreadable,
    Interrupted,
    CheckNotRun,
    TookTooLong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnitState {
    Waiting,
    Running,
    Ended,
    Unknown,
}

pub(crate) trait VerifyUnit {
    fn state(&mut self) -> impl Future<Output = UnitState> + Send;
    fn changed(&mut self) -> impl Future<Output = ()> + Send;
}

pub(crate) struct SystemdUnit {
    watch: Option<UnitWatch>,
}

struct UnitWatch {
    properties: PropertiesProxy<'static>,
    changes: PropertiesChangedStream,
}

impl SystemdUnit {
    async fn watched() -> Self {
        Self {
            watch: unit_watch().await.ok(),
        }
    }
}

impl VerifyUnit for SystemdUnit {
    async fn state(&mut self) -> UnitState {
        let Some(watch) = &mut self.watch else {
            return UnitState::Unknown;
        };
        match watch
            .properties
            .get_all(InterfaceName::from_static_str_unchecked(UNIT))
            .await
        {
            Ok(properties) => {
                UnitFacts::of(&properties).map_or(UnitState::Unknown, |facts| facts.state())
            }
            Err(_) => UnitState::Unknown,
        }
    }

    async fn changed(&mut self) {
        let next = match &mut self.watch {
            Some(watch) => future::poll_fn(|cx| Pin::new(&mut watch.changes).poll_next(cx)).await,
            None => None,
        };
        if next.is_none() {
            self.watch = None;
            time::sleep(LOOK_AGAIN_AFTER).await;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one property systemd reports for the unit"
)]
struct UnitFacts {
    active: String,
    has_run: bool,
    job_queued: bool,
    condition_failed: bool,
    assert_failed: bool,
}

impl UnitFacts {
    fn of(properties: &HashMap<String, OwnedValue>) -> Option<Self> {
        let Some(Value::Str(active)) = property(properties, "ActiveState") else {
            return None;
        };
        let Some(Value::U64(left_inactive)) =
            property(properties, "InactiveExitTimestampMonotonic")
        else {
            return None;
        };
        let Some(Value::Structure(job)) = property(properties, "Job") else {
            return None;
        };
        let Some(Value::U32(job_id)) = job.fields().first() else {
            return None;
        };
        Some(Self {
            active: active.as_str().to_owned(),
            has_run: *left_inactive != 0,
            job_queued: *job_id != 0,
            condition_failed: checked_false(
                properties,
                "ConditionResult",
                "ConditionTimestampMonotonic",
            ),
            assert_failed: checked_false(properties, "AssertResult", "AssertTimestampMonotonic"),
        })
    }

    fn state(&self) -> UnitState {
        let gave_up = self.has_run || self.condition_failed || self.assert_failed;
        match self.active.as_str() {
            "activating" | "reloading" | "refreshing" => UnitState::Running,
            "active" | "failed" | "deactivating" => UnitState::Ended,
            "inactive" if gave_up || !self.job_queued => UnitState::Ended,
            "inactive" => UnitState::Waiting,
            _ => UnitState::Unknown,
        }
    }
}

fn property<'p>(
    properties: &'p HashMap<String, OwnedValue>,
    name: &str,
) -> Option<&'p Value<'static>> {
    properties.get(name).map(|value| &**value)
}

fn checked_false(properties: &HashMap<String, OwnedValue>, result: &str, checked_at: &str) -> bool {
    let checked = matches!(property(properties, checked_at), Some(Value::U64(at)) if *at != 0);
    checked && matches!(property(properties, result), Some(Value::Bool(false)))
}

pub fn verify(medium_dir: &Path, out_dir: &Path) -> anyhow::Result<()> {
    let result = match key_line(RELEASE_PUB) {
        Some(release_key) => checked(medium_dir, release_key),
        None => MediumResult::Failed {
            fault: MediumFault::NoReleaseKey,
            path: None,
        },
    };
    result_file::write_result(out_dir, RESULT_FILE, &result)
        .with_context(|| format!("writing the result in {}", out_dir.display()))?;
    match result {
        MediumResult::Passed { .. } => Ok(()),
        MediumResult::Failed { fault, path } => Err(anyhow::anyhow!(
            "the medium in {} failed its check: {fault:?} {}",
            medium_dir.display(),
            path.unwrap_or_default()
        )),
    }
}

pub(crate) async fn read_result(out_dir: &Path) -> Result<Option<MediumResult>, ResultFileError> {
    result_file::read_result(out_dir, RESULT_FILE).await
}

pub(crate) async fn result_when_written(out_dir: &Path) -> Result<MediumResult, ResultFileError> {
    let mut unit = SystemdUnit::watched().await;
    result_or_end(out_dir, &mut unit, CHECK_DEADLINE).await
}

pub(crate) async fn result_or_end<U: VerifyUnit>(
    out_dir: &Path,
    unit: &mut U,
    deadline: Duration,
) -> Result<MediumResult, ResultFileError> {
    let give_up_at = Instant::now() + deadline;
    loop {
        if let Some(result) = read_result(out_dir).await? {
            return Ok(result);
        }
        if unit.state().await == UnitState::Ended {
            let written = read_result(out_dir).await?;
            return Ok(written.unwrap_or_else(|| not_checked(MediumFault::CheckNotRun)));
        }
        if time::timeout_at(give_up_at, unit.changed()).await.is_err() {
            return Ok(not_checked(MediumFault::TookTooLong));
        }
    }
}

fn not_checked(fault: MediumFault) -> MediumResult {
    MediumResult::Failed { fault, path: None }
}

async fn unit_watch() -> zbus::Result<UnitWatch> {
    let connection = Connection::system().await?;
    let reply = connection
        .call_method(
            Some(SYSTEMD),
            SYSTEMD_PATH,
            Some(MANAGER),
            "LoadUnit",
            &(VERIFY_UNIT,),
        )
        .await?;
    let unit: OwnedObjectPath = reply.body().deserialize()?;
    connection
        .call_method(Some(SYSTEMD), SYSTEMD_PATH, Some(MANAGER), "Subscribe", &())
        .await?;
    let properties = PropertiesProxy::builder(&connection)
        .destination(SYSTEMD)?
        .path(unit.into_inner())?
        .build()
        .await?;
    let changes = properties.receive_properties_changed().await?;
    Ok(UnitWatch {
        properties,
        changes,
    })
}

fn key_line(public_key_file: &str) -> Option<&str> {
    public_key_file
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.starts_with(COMMENT_MARK))
}

fn checked(medium_dir: &Path, release_key: &str) -> MediumResult {
    let never_cancelled = AtomicBool::new(false);
    match mars_image_writer::verify_medium(medium_dir, release_key, &never_cancelled, &mut |_| {}) {
        Ok(checked) => MediumResult::Passed {
            files: checked.files,
            bytes: checked.bytes,
        },
        Err(error) => failed(&error),
    }
}

fn failed(error: &MediumError) -> MediumResult {
    let (fault, path) = match error {
        MediumError::Read { path, .. } => (MediumFault::Unreadable, Some(path)),
        MediumError::Missing { path } => (MediumFault::Missing, Some(path)),
        MediumError::WrongSize { path, .. } => (MediumFault::WrongSize, Some(path)),
        MediumError::Damaged { path } => (MediumFault::Damaged, Some(path)),
        MediumError::BadReleaseKey => (MediumFault::BadReleaseKey, None),
        MediumError::BadSignature => (MediumFault::BadSignature, None),
        MediumError::BadManifest { .. } => (MediumFault::BadManifest, None),
        MediumError::Priority(_) | MediumError::Resources(_) | MediumError::Cancelled => {
            (MediumFault::Interrupted, None)
        }
    };
    MediumResult::Failed {
        fault,
        path: path.map(|path| path.display().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_failure_names_the_file_it_is_about() {
        let damaged = MediumError::Damaged {
            path: PathBuf::from("x86_64/airootfs.sfs"),
        };
        assert_eq!(
            failed(&damaged),
            MediumResult::Failed {
                fault: MediumFault::Damaged,
                path: Some("x86_64/airootfs.sfs".to_owned()),
            }
        );
        assert_eq!(
            serde_json::to_value(failed(&MediumError::BadSignature)).unwrap(),
            serde_json::json!({"state": "failed", "fault": "bad_signature", "path": null})
        );
    }

    struct Scripted {
        states: Vec<UnitState>,
        changes_seen: usize,
    }

    impl VerifyUnit for Scripted {
        async fn state(&mut self) -> UnitState {
            let last = self.states.len() - 1;
            self.states[self.changes_seen.min(last)]
        }

        async fn changed(&mut self) {
            if self.changes_seen + 1 >= self.states.len() {
                future::pending::<()>().await;
            }
            self.changes_seen += 1;
        }
    }

    fn wait_through(out: &Path, states: Vec<UnitState>, deadline: Duration) -> MediumResult {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let mut unit = Scripted {
            states,
            changes_seen: 0,
        };
        runtime
            .block_on(result_or_end(out, &mut unit, deadline))
            .unwrap()
    }

    fn wait_with(out: &Path, unit: UnitState, deadline: Duration) -> MediumResult {
        wait_through(out, vec![unit], deadline)
    }

    #[test]
    fn a_unit_that_ends_after_a_change_is_read_once_it_has() {
        let out = tempfile::tempdir().unwrap();
        assert_eq!(
            wait_through(
                out.path(),
                vec![UnitState::Waiting, UnitState::Running, UnitState::Ended],
                Duration::from_mins(1)
            ),
            not_checked(MediumFault::CheckNotRun)
        );
    }

    fn unit_properties(active: &str, left_inactive: u64, job: u32) -> HashMap<String, OwnedValue> {
        let owned = |value: Value<'_>| OwnedValue::try_from(value).unwrap();
        let job_path =
            zbus::zvariant::ObjectPath::try_from("/org/freedesktop/systemd1/job/7").unwrap();
        HashMap::from([
            ("ActiveState".to_owned(), owned(Value::from(active))),
            (
                "InactiveExitTimestampMonotonic".to_owned(),
                owned(Value::from(left_inactive)),
            ),
            ("Job".to_owned(), owned(Value::from((job, job_path)))),
            ("ConditionResult".to_owned(), owned(Value::from(true))),
            (
                "ConditionTimestampMonotonic".to_owned(),
                owned(Value::from(0_u64)),
            ),
            ("AssertResult".to_owned(), owned(Value::from(true))),
            (
                "AssertTimestampMonotonic".to_owned(),
                owned(Value::from(0_u64)),
            ),
        ])
    }

    fn state_of(properties: &HashMap<String, OwnedValue>) -> UnitState {
        UnitFacts::of(properties).unwrap().state()
    }

    #[test]
    fn a_start_job_still_queued_is_waiting_and_one_that_went_away_is_ended() {
        assert_eq!(
            state_of(&unit_properties("inactive", 0, 7)),
            UnitState::Waiting
        );
        assert_eq!(
            state_of(&unit_properties("inactive", 0, 0)),
            UnitState::Ended
        );
        assert_eq!(
            state_of(&unit_properties("inactive", 12, 0)),
            UnitState::Ended
        );
    }

    #[test]
    fn a_false_condition_or_assert_is_ended() {
        for (result, checked_at) in [
            ("ConditionResult", "ConditionTimestampMonotonic"),
            ("AssertResult", "AssertTimestampMonotonic"),
        ] {
            let mut properties = unit_properties("inactive", 0, 7);
            properties.insert(
                result.to_owned(),
                OwnedValue::try_from(Value::from(false)).unwrap(),
            );
            assert_eq!(state_of(&properties), UnitState::Waiting, "{result}");
            properties.insert(
                checked_at.to_owned(),
                OwnedValue::try_from(Value::from(5_u64)).unwrap(),
            );
            assert_eq!(state_of(&properties), UnitState::Ended, "{result}");
        }
    }

    #[test]
    fn missing_unit_properties_cannot_tell() {
        let mut properties = unit_properties("inactive", 0, 7);
        properties.remove("Job");
        assert_eq!(UnitFacts::of(&properties), None);
    }

    #[test]
    fn a_check_unit_that_ended_without_a_result_is_a_failed_check() {
        let out = tempfile::tempdir().unwrap();
        assert_eq!(
            wait_with(out.path(), UnitState::Ended, Duration::from_mins(1)),
            not_checked(MediumFault::CheckNotRun)
        );
    }

    #[test]
    fn a_check_that_never_ends_fails_at_the_deadline() {
        let out = tempfile::tempdir().unwrap();
        assert_eq!(
            wait_with(out.path(), UnitState::Running, Duration::from_millis(20)),
            not_checked(MediumFault::TookTooLong)
        );
        assert_eq!(
            wait_with(out.path(), UnitState::Waiting, Duration::from_millis(20)),
            not_checked(MediumFault::TookTooLong)
        );
    }

    #[test]
    fn a_written_result_wins_whatever_the_unit_says() {
        let out = tempfile::tempdir().unwrap();
        let passed = MediumResult::Passed { files: 3, bytes: 9 };
        result_file::write_result(out.path(), RESULT_FILE, &passed).unwrap();
        assert_eq!(
            wait_with(out.path(), UnitState::Ended, Duration::from_mins(1)),
            passed
        );
    }

    #[test]
    fn systemd_states_map_to_waiting_running_or_ended() {
        assert_eq!(
            state_of(&unit_properties("activating", 3, 7)),
            UnitState::Running
        );
        assert_eq!(state_of(&unit_properties("failed", 3, 0)), UnitState::Ended);
        assert_eq!(state_of(&unit_properties("active", 3, 0)), UnitState::Ended);
        assert_eq!(
            state_of(&unit_properties("maintenance", 3, 0)),
            UnitState::Unknown
        );
    }

    #[test]
    fn the_key_is_the_line_after_the_comment() {
        let public_key_file = "untrusted comment: minisign public key 1\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3\n";
        assert_eq!(
            key_line(public_key_file),
            Some("RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3")
        );
        assert_eq!(key_line("untrusted comment: nothing\n\n"), None);
    }

    #[test]
    fn a_medium_without_a_signed_manifest_fails_and_says_so() {
        let medium = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        assert!(verify(medium.path(), out.path()).is_err());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let result = runtime.block_on(read_result(out.path())).unwrap().unwrap();
        assert!(matches!(result, MediumResult::Failed { .. }));
    }
}
