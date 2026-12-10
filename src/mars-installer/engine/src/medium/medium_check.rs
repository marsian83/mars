use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::Context;
use mars_image_writer::MediumError;
use serde::Deserialize;
use serde::Serialize;
use tokio::time;

use crate::result_file;
use crate::result_file::ResultFileError;

pub const RESULT_FILE: &str = "medium.json";
const RELEASE_PUB: &str = include_str!("../../../release.pub");
const COMMENT_MARK: &str = "untrusted comment:";
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(2);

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
    loop {
        if let Some(result) = read_result(out_dir).await? {
            return Ok(result);
        }
        time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

fn key_line(public_key_file: &str) -> Option<&str> {
    public_key_file
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(COMMENT_MARK))
        .last()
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
