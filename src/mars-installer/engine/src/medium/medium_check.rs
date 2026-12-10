use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::Context;
use mars_image_writer::MediumError;
use serde::Deserialize;
use serde::Serialize;
use tokio::time;
use tokio::time::Instant;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;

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
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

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
    fn state(&self) -> impl Future<Output = UnitState> + Send;
}

pub(crate) struct SystemdUnit;

impl VerifyUnit for SystemdUnit {
    async fn state(&self) -> UnitState {
        systemd_unit_state().await.unwrap_or(UnitState::Unknown)
    }
}

pub(crate) struct Patience {
    pub(crate) deadline: Duration,
    pub(crate) look_again_after: Duration,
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
    let patience = Patience {
        deadline: CHECK_DEADLINE,
        look_again_after: LOOK_AGAIN_AFTER,
    };
    result_or_end(out_dir, &SystemdUnit, &patience).await
}

pub(crate) async fn result_or_end<U: VerifyUnit>(
    out_dir: &Path,
    unit: &U,
    patience: &Patience,
) -> Result<MediumResult, ResultFileError> {
    let give_up_at = Instant::now() + patience.deadline;
    loop {
        if let Some(result) = read_result(out_dir).await? {
            return Ok(result);
        }
        if unit.state().await == UnitState::Ended {
            let written = read_result(out_dir).await?;
            return Ok(written.unwrap_or_else(|| not_checked(MediumFault::CheckNotRun)));
        }
        if Instant::now() >= give_up_at {
            return Ok(not_checked(MediumFault::TookTooLong));
        }
        time::sleep(patience.look_again_after).await;
    }
}

fn not_checked(fault: MediumFault) -> MediumResult {
    MediumResult::Failed { fault, path: None }
}

async fn systemd_unit_state() -> zbus::Result<UnitState> {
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
    let active: String = unit_property(&connection, &unit, "ActiveState")
        .await?
        .try_into()?;
    let left_inactive: u64 = unit_property(&connection, &unit, "InactiveExitTimestampMonotonic")
        .await?
        .try_into()?;
    Ok(unit_state(&active, left_inactive != 0))
}

async fn unit_property(
    connection: &Connection,
    unit: &OwnedObjectPath,
    name: &str,
) -> zbus::Result<OwnedValue> {
    let reply = connection
        .call_method(
            Some(SYSTEMD),
            unit.as_str(),
            Some(PROPERTIES),
            "Get",
            &(UNIT, name),
        )
        .await?;
    reply.body().deserialize()
}

fn unit_state(active: &str, has_run: bool) -> UnitState {
    match active {
        "activating" | "reloading" | "refreshing" => UnitState::Running,
        "active" | "failed" | "deactivating" => UnitState::Ended,
        "inactive" if has_run => UnitState::Ended,
        "inactive" => UnitState::Waiting,
        _ => UnitState::Unknown,
    }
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

    struct Scripted(UnitState);

    impl VerifyUnit for Scripted {
        async fn state(&self) -> UnitState {
            self.0
        }
    }

    fn wait_with(out: &Path, unit: UnitState, deadline: Duration) -> MediumResult {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let patience = Patience {
            deadline,
            look_again_after: Duration::from_millis(1),
        };
        runtime
            .block_on(result_or_end(out, &Scripted(unit), &patience))
            .unwrap()
    }

    #[test]
    fn a_check_unit_that_ended_without_a_result_is_a_failed_check() {
        let out = tempfile::tempdir().unwrap();
        assert_eq!(
            wait_with(out.path(), UnitState::Ended, Duration::from_secs(60)),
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
            wait_with(out.path(), UnitState::Ended, Duration::from_secs(60)),
            passed
        );
    }

    #[test]
    fn systemd_states_map_to_waiting_running_or_ended() {
        assert_eq!(unit_state("inactive", false), UnitState::Waiting);
        assert_eq!(unit_state("inactive", true), UnitState::Ended);
        assert_eq!(unit_state("activating", true), UnitState::Running);
        assert_eq!(unit_state("failed", true), UnitState::Ended);
        assert_eq!(unit_state("active", true), UnitState::Ended);
        assert_eq!(unit_state("maintenance", true), UnitState::Unknown);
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
