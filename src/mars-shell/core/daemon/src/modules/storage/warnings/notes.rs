use serde_json::{Value, json};

use super::super::NOTE_CLOSED;
use super::super::disks::{Disk, Holds};
use super::failing::Drive;
use crate::util::byte_words::byte_words;
use crate::util::disk_space::DiskSpace;
use crate::util::xdg;

pub(super) const ABOUT_A_DISK: &str = "storage-full:";
pub(super) const ABOUT_A_DRIVE: &str = "storage-failing:";
const WHAT_TO_DO: &str = "Copy what you can't lose to another drive or online.";
const APP: &str = "Storage";
const SETTINGS_PAGE: &str = "storage";
const ICON: &str = "drive-harddisk";
const NORMAL: u8 = 1;
const CRITICAL: u8 = 2;
const CRITICAL_BELOW: u64 = 1_000_000_000;
const CLICK: &str = "default";

struct Words {
    summary: String,
    consequence: &'static str,
    advice: &'static str,
    click: &'static str,
}

fn words(disk: &Disk) -> Words {
    const LOOK_IN_STORAGE: &str = " Storage shows what is safe to remove.";
    const OPEN_STORAGE: &str = "Open Storage";
    match disk.holds {
        Holds::SystemAndHome => Words {
            summary: "Your computer is almost full".to_string(),
            consequence: "Without room, updates fail and apps can't save your work.",
            advice: LOOK_IN_STORAGE,
            click: OPEN_STORAGE,
        },
        Holds::System => Words {
            summary: "The system disk is almost full".to_string(),
            consequence: "Without room, updates and new apps can't be installed.",
            advice: " Removing apps you don't use is a good start.",
            click: "Open Store",
        },
        Holds::Home => Words {
            summary: "The disk with your files is almost full".to_string(),
            consequence: "Without room, apps can't save your work.",
            advice: LOOK_IN_STORAGE,
            click: OPEN_STORAGE,
        },
        Holds::Neither => {
            let name = disk.top.file_name().unwrap_or(disk.top.as_os_str());
            Words {
                summary: format!("{} is almost full", name.to_string_lossy()),
                consequence: "Without room, nothing new can be saved there.",
                advice: "",
                click: "Open Files",
            }
        }
    }
}

#[must_use]
pub(super) fn where_a_click_goes(key: &str, disks: &[Disk]) -> (&'static str, &'static str, Value) {
    if key.starts_with(ABOUT_A_DRIVE) {
        let home = xdg::home();
        return (
            "explorer",
            "explorer.show",
            json!({"folders": [home.to_string_lossy()]}),
        );
    }
    let id = key.strip_prefix(ABOUT_A_DISK).unwrap_or_default();
    where_room_is_made(disks.iter().find(|disk| disk.id == id))
}

fn where_room_is_made(disk: Option<&Disk>) -> (&'static str, &'static str, Value) {
    match disk {
        Some(disk) if disk.holds == Holds::System => {
            ("store", "store.open", json!({"page": "installed"}))
        }
        Some(disk) if disk.holds == Holds::Neither => {
            let folder = disk.top.to_string_lossy();
            ("explorer", "explorer.show", json!({"folders": [folder]}))
        }
        _ => ("settings", "settings.open", json!({"page": SETTINGS_PAGE})),
    }
}

#[must_use]
pub(super) fn nearly_full(disk: &Disk, space: DiskSpace) -> Value {
    let free = byte_words(space.free);
    let words = words(disk);
    let urgency = if space.free < CRITICAL_BELOW {
        CRITICAL
    } else {
        NORMAL
    };
    let body = format!("{free} is left. {}{}", words.consequence, words.advice);
    let mut note = json!({"app": APP, "summary": words.summary, "body": body, "icon": ICON,
                          "urgency": urgency, "key": format!("{ABOUT_A_DISK}{}", disk.id),
                          "actions": [[CLICK, words.click]], "closed_to": NOTE_CLOSED});
    if disk.holds == Holds::Neither {
        note["said_to_others"] = json!({"summary": "A disk is almost full", "body": body});
    }
    note
}

#[must_use]
pub(super) fn failing(drive: &Drive, is_sure: bool) -> Value {
    let name = if drive.name.is_empty() {
        "A drive in this computer"
    } else {
        &drive.name
    };
    let (summary, body) = if is_sure {
        (
            "A drive is failing. Back up your files now",
            format!("{name} may stop working at any time. {WHAT_TO_DO}"),
        )
    } else {
        (
            "A drive may be failing. Back up your files now",
            format!("{name} has new damaged spots, so some files may not open. {WHAT_TO_DO}"),
        )
    };
    json!({"app": APP, "summary": summary,
           "body": body,
           "icon": ICON, "urgency": CRITICAL, "key": format!("{ABOUT_A_DRIVE}{}", drive.id),
           "actions": [[CLICK, "Open Files"]], "closed_to": NOTE_CLOSED})
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn disk(holds: Holds, top: &str) -> Disk {
        Disk {
            id: "an-id".to_string(),
            source: "/dev/sda1".to_string(),
            top: PathBuf::from(top),
            holds,
        }
    }

    fn note(holds: Holds, top: &str, free: u64) -> Value {
        let space = DiskSpace {
            total: 100_000_000_000,
            free,
        };
        nearly_full(&disk(holds, top), space)
    }

    #[test]
    fn the_disk_that_is_full_is_named_but_not_to_others() {
        for (holds, top, summary) in [
            (Holds::SystemAndHome, "/", "Your computer is almost full"),
            (Holds::System, "/", "The system disk is almost full"),
            (
                Holds::Home,
                "/home",
                "The disk with your files is almost full",
            ),
            (Holds::Neither, "/mnt/Films", "Films is almost full"),
        ] {
            assert_eq!(note(holds, top, CRITICAL_BELOW)["summary"], summary);
        }
        let to_others =
            note(Holds::Neither, "/mnt/Films", CRITICAL_BELOW)["said_to_others"].clone();
        assert_eq!(to_others["summary"], "A disk is almost full");
        assert!(!to_others.to_string().contains("Films"));
    }

    #[test]
    fn a_drive_that_only_may_be_failing_is_not_said_to_be_failing() {
        let drive = Drive {
            name: "Maker Disk".to_string(),
            ..Drive::default()
        };
        let sure = failing(&drive, true);
        assert_eq!(
            sure["summary"],
            "A drive is failing. Back up your files now"
        );
        assert_eq!(
            sure["body"],
            "Maker Disk may stop working at any time. Copy what you can't lose to another drive or online."
        );
        let perhaps = failing(&drive, false);
        assert_eq!(
            perhaps["summary"],
            "A drive may be failing. Back up your files now"
        );
        assert_eq!(
            perhaps["body"],
            "Maker Disk has new damaged spots, so some files may not open. Copy what you can't lose to another drive or online."
        );
    }

    #[test]
    fn under_a_gigabyte_it_shows_in_quiet_times() {
        let urgency = |free| note(Holds::SystemAndHome, "/", free)["urgency"].clone();
        assert_eq!(urgency(CRITICAL_BELOW), NORMAL);
        assert_eq!(urgency(CRITICAL_BELOW - 1), CRITICAL);
    }

    #[test]
    fn a_click_goes_where_this_disk_gets_room() {
        let clicked = |holds, top| {
            let key = note(holds, top, CRITICAL_BELOW)["key"].clone();
            where_a_click_goes(key.as_str().unwrap_or_default(), &[disk(holds, top)])
        };
        let films = clicked(Holds::Neither, "/mnt/Films").2;
        assert_eq!(films, json!({"folders": ["/mnt/Films"]}));
        assert_eq!(clicked(Holds::System, "/").0, "store");
        for with_home in [
            clicked(Holds::SystemAndHome, "/"),
            clicked(Holds::Home, "/home"),
            where_room_is_made(None),
        ] {
            assert_eq!(with_home.1, "settings.open");
            assert_eq!(with_home.2, json!({"page": "storage"}));
        }
        assert_eq!(
            where_a_click_goes("storage-failing:a-drive", &[]).1,
            "explorer.show"
        );
    }
}
