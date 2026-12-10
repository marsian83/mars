use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::super::mime::MimeDb;
use super::StopsOnDrop;
use crate::mailbox::CmdError;
use crate::modules::fileops::mounts::FILE_SYSTEM_LIMIT;
use crate::modules::helper_ops;
use crate::util::helper::{Helper, HelperError};
use crate::util::wire_path::wire_path;

mod planning;
mod runs;

use planning::{Planned, placed, planned};
use runs::{Run, remove_if_empty};

#[cfg(test)]
pub(super) use runs::LARGEST_IN_MEMORY;
pub(crate) use runs::{CopyRoots, remove_folder};

const EXITS_WITH_THE_CALL: Duration = Duration::ZERO;
const PRIVATE: u32 = 0o700;
const MOST_UNPACKED_PER_ARCHIVE_BYTE: u64 = 1_000;

#[must_use]
pub(crate) fn bomb_limit(archive_size: u64) -> u64 {
    archive_size.saturating_mul(MOST_UNPACKED_PER_ARCHIVE_BYTE)
}

pub(crate) struct Unpacking {
    pub path: PathBuf,
    pub copies: CopyRoots,
    pub declared_size: Option<u64>,
    pub password: Option<String>,
    pub most: Option<u64>,
}

#[derive(Debug)]
pub(crate) struct Copied {
    pub path: PathBuf,
    pub folder: PathBuf,
    pub archive: PathBuf,
}

enum Unpack {
    PastMemory,
    NoRoom(CmdError),
    Refused(CmdError),
}

impl From<CmdError> for Unpack {
    fn from(error: CmdError) -> Unpack {
        Unpack::Refused(error)
    }
}

impl Unpack {
    fn answer(self) -> CmdError {
        match self {
            Unpack::PastMemory => too_big(),
            Unpack::NoRoom(error) | Unpack::Refused(error) => error,
        }
    }
}

pub(crate) async fn unpacked(asked: Unpacking, mime: Arc<MimeDb>) -> Result<Copied, CmdError> {
    let disk = asked.copies.on_disk.clone();
    let first = asked.copies.for_size(asked.declared_size).clone();
    let in_memory = first.cap.is_some();
    let spill = in_memory.then(|| disk.clone());
    match unpacked_under(&asked, first, spill, Arc::clone(&mime)).await {
        Err(Unpack::PastMemory | Unpack::NoRoom(_)) if in_memory => {
            unpacked_under(&asked, disk, None, mime)
                .await
                .map_err(Unpack::answer)
        }
        done => done.map_err(Unpack::answer),
    }
}

async fn unpacked_under(
    asked: &Unpacking,
    run: Run,
    spill: Option<Run>,
    mime: Arc<MimeDb>,
) -> Result<Copied, Unpack> {
    let path = asked.path.clone();
    let cap = run.cap;
    let planning = tokio::task::spawn_blocking(move || planned(&path, &mime, &run, spill.as_ref()));
    let plan = tokio::time::timeout(FILE_SYSTEM_LIMIT, planning)
        .await
        .map_err(|_| CmdError::unavailable("That place didn't answer in time".into()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))??;
    let copied = plan.copied();
    let Some(staging) = plan.staging.clone() else {
        return Ok(copied);
    };
    let wanted = asked.most.unwrap_or_else(|| bomb_limit(plan.archive_size));
    let limit = cap.map_or(wanted, |cap| cap.min(wanted));
    let extracted = extracted_into_staging(&plan, &staging, asked.password.clone(), limit).await;
    let extracted = extracted.map_err(|error| match error {
        HelperError::Failed(failure) if failure.code == "bomb" && limit < wanted => {
            Unpack::PastMemory
        }
        HelperError::Failed(failure) if failure.code == "bomb" && asked.most.is_some() => {
            Unpack::Refused(too_big())
        }
        other => Unpack::Refused(failed(&other)),
    });
    tokio::task::spawn_blocking(move || {
        let placed = extracted.and_then(|()| placed(&plan, &staging).map_err(Unpack::from));
        remove_folder(&staging);
        if matches!(placed, Err(Unpack::PastMemory)) {
            remove_if_empty(&plan.folder);
        }
        placed
    })
    .await
    .map_err(|error| CmdError::new("failed", error.to_string()))??;
    Ok(copied)
}

async fn extracted_into_staging(
    plan: &Planned,
    staging: &Path,
    password: Option<String>,
    limit: u64,
) -> Result<(), HelperError> {
    let args = json!({
        "archive": wire_path(&plan.inside.archive),
        "into": wire_path(staging),
        "picks": [plan.inside.inner],
        "limit": limit,
        "password": password,
    });
    let helper = Helper::spawn(helper_ops::program(), EXITS_WITH_THE_CALL)?;
    let _stops = StopsOnDrop(helper.clone());
    helper
        .call("archives.extract", args)?
        .answer()
        .await
        .map(|_| ())
}

fn too_big() -> CmdError {
    CmdError::new("too_big", "This file is too big to preview".to_string())
}

fn failed(error: &HelperError) -> CmdError {
    match error {
        HelperError::Failed(failure) => {
            let code = match failure.code.as_str() {
                "encrypted" => "encrypted",
                "bomb" => "bomb",
                _ => "failed",
            };
            CmdError::new(code, failure.msg.clone())
        }
        other => CmdError::new("failed", other.to_string()),
    }
}
