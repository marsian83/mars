use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::util::atomic_file::{Link, write_atomically};
use crate::util::xdg;

const ONLY_THE_USERS: u32 = 0o600;
const A_HEALTHY_DRIVE_IS_KEPT_FOR: Duration = Duration::from_hours(30 * 24);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Moment(u64);

impl Moment {
    #[must_use]
    pub(super) fn of(at: SystemTime) -> Moment {
        Moment(
            at.duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs()),
        )
    }

    #[must_use]
    pub(super) fn is_away_from(self, now: Moment, by: Duration) -> bool {
        now.0.abs_diff(self.0) >= by.as_secs()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Trouble {
    SaysItIsFailing,
    OutOfSpare,
    MoreErrors,
}

impl Trouble {
    #[must_use]
    pub(super) fn is_sure(self) -> bool {
        self != Trouble::MoreErrors
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct DriveMemory {
    pub(super) errors: Option<u64>,
    pub(super) told: BTreeSet<Trouble>,
    pub(super) told_at: Moment,
    pub(super) dismissed: bool,
    pub(super) seen_at: Moment,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DiskMemory {
    pub(super) free_when_told: u64,
    pub(super) dismissed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Memory {
    pub(super) nearly_full: BTreeMap<String, DiskMemory>,
    pub(super) drives: BTreeMap<String, DriveMemory>,
    pub(super) health_read_at: Moment,
    pub(super) udisks_started_at: Moment,
}

#[must_use]
pub(super) fn file() -> PathBuf {
    xdg::state().join("mars/storage-warnings.json")
}

impl Memory {
    pub(super) fn forget_healthy_drives_long_gone(&mut self, now: Moment) {
        self.drives.retain(|_, drive| {
            !drive.told.is_empty() || !drive.seen_at.is_away_from(now, A_HEALTHY_DRIVE_IS_KEPT_FOR)
        });
    }
}

#[must_use]
pub(super) fn load<T: Default + DeserializeOwned>(path: &Path) -> T {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::warn!("storage: {}: {error}", path.display());
            }
            return T::default();
        }
    };
    serde_json::from_slice(&text).unwrap_or_else(|error| {
        log::warn!("storage: {}: {error}", path.display());
        T::default()
    })
}

pub(super) fn save(path: &Path, what: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(ONLY_THE_USERS)
        .open(path)?;
    let text = serde_json::to_vec(what).map_err(io::Error::other)?;
    write_atomically(path, &text, Link::Replace)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_hours(24);

    #[test]
    fn a_healthy_drive_is_forgotten_after_a_month_and_a_failing_one_is_kept() {
        let now = UNIX_EPOCH + DAY * 1000;
        let seen = |days: u32, told: &[Trouble]| DriveMemory {
            seen_at: Moment::of(now - DAY * days),
            told: told.iter().copied().collect(),
            ..DriveMemory::default()
        };
        let mut memory = Memory {
            drives: BTreeMap::from([
                ("here".to_string(), seen(1, &[])),
                ("gone".to_string(), seen(31, &[])),
                ("failing".to_string(), seen(31, &[Trouble::OutOfSpare])),
            ]),
            ..Memory::default()
        };
        memory.forget_healthy_drives_long_gone(Moment::of(now));
        let kept: Vec<&str> = memory.drives.keys().map(String::as_str).collect();
        assert_eq!(kept, ["failing", "here"]);
    }
}
