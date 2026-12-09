use std::fs;

use jiff::Timestamp;
use rustix::time::ClockId;
use serde::Serialize;

use super::places::Places;

pub(super) const TROUBLE: &str = "trouble";
pub(super) const CHECK_PASSED: &str = "good";
pub(super) const PACMAN_LOCK: &str = "db.lck";
pub(super) const UNDONE: &str = "undone";
pub(super) const UNDONE_NEW: &str = "undone.new";
pub(super) const UNDO_MISSING: &str = "undo-missing";
const UNDO_PENDING: [&str; 3] = [UNDONE, UNDONE_NEW, UNDO_MISSING];
const BOOT_COUNT_PATH: &str = "LoaderBootCountPath-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
const EFIVAR_ATTRIBUTE_BYTES: usize = 4;
const COUNTED_MAIN_ENTRY: &str = "mars+";
const UNDO_TO_ACTION: &str = "com.marslinux.undo.undo-to";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Blocked {
    OldSystem,
    Trouble,
    UndoPending,
    Counted,
    Busy,
}

#[must_use]
pub(super) fn blocked(places: &Places, updated: Option<i64>) -> Option<Blocked> {
    let run_state = places.run_state();
    let boot_state = places.boot_state();
    if !undo_to_installed(places) {
        return Some(Blocked::OldSystem);
    }
    if run_state.join(TROUBLE).exists() {
        return Some(Blocked::Trouble);
    }
    if UNDO_PENDING
        .iter()
        .any(|name| boot_state.join(name).exists())
    {
        return Some(Blocked::UndoPending);
    }
    let boot_being_tried = boot_counted(places) && !run_state.join(CHECK_PASSED).exists();
    if boot_being_tried || updated.is_some_and(updated_since_boot) {
        return Some(Blocked::Counted);
    }
    if places.pacman_db().join(PACMAN_LOCK).exists() {
        return Some(Blocked::Busy);
    }
    None
}

fn undo_to_installed(places: &Places) -> bool {
    fs::read_to_string(places.undo_policy()).is_ok_and(|policy| policy.contains(UNDO_TO_ACTION))
}

fn boot_counted(places: &Places) -> bool {
    let Ok(variable) = fs::read(places.efivar(BOOT_COUNT_PATH)) else {
        return false;
    };
    let Some(value) = variable.get(EFIVAR_ATTRIBUTE_BYTES..) else {
        return false;
    };
    let units: Vec<u16> = value
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let loader_path = String::from_utf16_lossy(&units);
    let entry = loader_path
        .trim_end_matches('\0')
        .rsplit('\\')
        .next()
        .unwrap_or_default();
    entry.starts_with(COUNTED_MAIN_ENTRY)
}

fn updated_since_boot(updated: i64) -> bool {
    let since_boot = rustix::time::clock_gettime(ClockId::Boottime);
    let booted_at = Timestamp::now()
        .as_second()
        .saturating_sub(since_boot.tv_sec);
    updated > booted_at
}
