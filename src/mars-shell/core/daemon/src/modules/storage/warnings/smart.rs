use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::time;
use zbus::Connection;
use zbus::zvariant::OwnedValue;

use super::failing::Drive;
use crate::util::bus_call::{self, Call, CallError, Target};
use crate::util::objmgr;

const UDISKS: &str = "org.freedesktop.UDisks2";
const UDISKS_ROOT: &str = "/org/freedesktop/UDisks2";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const ATA: &str = "org.freedesktop.UDisks2.Drive.Ata";
const NVME: &str = "org.freedesktop.UDisks2.NVMe.Controller";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const READ_WITHIN: Duration = Duration::from_secs(10);
const ONE_DRIVE_WITHIN: Duration = Duration::from_secs(3);
const NOT_RUNNING: [&str; 2] = ["ServiceUnknown", "NameHasNoOwner"];
const NO_FLAGS: u32 = 0;
const ONLY_HOT: &str = "temperature";
const WHOLE_SPARE: u64 = 100;

type Interfaces = BTreeMap<String, Map<String, Value>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    IfRunning,
    Starting,
}

pub(super) async fn read(reach: Reach) -> Result<Vec<Drive>, CallError> {
    time::timeout(READ_WITHIN, drives_read(reach))
        .await
        .unwrap_or(Err(CallError::TimedOut(READ_WITHIN)))
}

#[must_use]
pub(super) fn is_not_running(error: &CallError) -> bool {
    NOT_RUNNING.contains(&error.short_name())
}

async fn drives_read(reach: Reach) -> Result<Vec<Drive>, CallError> {
    let connection = objmgr::system_bus().await?;
    if reach == Reach::Starting {
        start(&connection).await?;
    }
    let drives = drives(&connection).await;
    connection.close().await?;
    drives
}

async fn start(connection: &Connection) -> Result<(), CallError> {
    let bus = Target {
        service: "org.freedesktop.DBus",
        path: "/org/freedesktop/DBus",
        interface: "org.freedesktop.DBus",
    };
    let call = Call::never_starting("StartServiceByName", READ_WITHIN);
    let _already_running_or_not: u32 =
        bus_call::answered(connection, &bus, &call, &(UDISKS, NO_FLAGS)).await?;
    Ok(())
}

async fn drives(connection: &Connection) -> Result<Vec<Drive>, CallError> {
    let objects = objmgr::managed_objects(connection, UDISKS, UDISKS_ROOT).await?;
    let mut drives = Vec::new();
    for (path, interfaces) in &objects {
        let drive = if let Some(nvme) = interfaces.get(NVME) {
            let details = nvme_details(connection, path).await;
            nvme_drive(interfaces, nvme, &details)
        } else if let Some(ata) = interfaces.get(ATA) {
            ata_drive(interfaces, ata)
        } else {
            None
        };
        let blocks = blocks_of(&objects, path);
        drives.extend(drive.map(|drive| (path.clone(), Drive { blocks, ..drive })));
    }
    Ok(told_apart(drives))
}

fn blocks_of(objects: &BTreeMap<String, Interfaces>, drive: &str) -> BTreeSet<String> {
    let blocks = objects.iter().filter(|(_, interfaces)| {
        let block = interfaces.get(BLOCK);
        block.and_then(|block| block.get("Drive")?.as_str()) == Some(drive)
    });
    blocks
        .filter_map(|(path, _)| Some(path.rsplit_once('/')?.1.to_string()))
        .collect()
}

fn told_apart(drives: Vec<(String, Drive)>) -> Vec<Drive> {
    let ids: Vec<String> = drives.iter().map(|(_, drive)| drive.id.clone()).collect();
    drives
        .into_iter()
        .map(|(path, drive)| {
            let sharing = ids.iter().filter(|id| **id == drive.id).count();
            if drive.id.is_empty() || sharing > 1 {
                Drive { id: path, ..drive }
            } else {
                drive
            }
        })
        .collect()
}

async fn nvme_details(connection: &Connection, path: &str) -> HashMap<String, u64> {
    let target = Target {
        service: UDISKS,
        path,
        interface: NVME,
    };
    let call = Call::never_starting("SmartGetAttributes", ONE_DRIVE_WITHIN);
    let no_options: HashMap<&str, OwnedValue> = HashMap::new();
    let answer: Result<HashMap<String, OwnedValue>, _> =
        bus_call::answered(connection, &target, &call, &no_options).await;
    match answer {
        Ok(details) => details
            .iter()
            .filter_map(|(name, value)| Some((name.clone(), whole_number(value)?)))
            .collect(),
        Err(error) => {
            log::info!("storage: a drive tells no details: {}", error.short_name());
            HashMap::new()
        }
    }
}

fn whole_number(value: &OwnedValue) -> Option<u64> {
    u8::try_from(value)
        .map(u64::from)
        .or_else(|_| u64::try_from(value))
        .ok()
}

fn was_read(health: &Map<String, Value>) -> bool {
    health
        .get("SmartUpdated")
        .and_then(Value::as_u64)
        .is_some_and(|at| at > 0)
}

fn named(interfaces: &Interfaces) -> Option<Drive> {
    let about = interfaces.get(DRIVE)?;
    let text = |name: &str| {
        about
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
    };
    let name = format!("{} {}", text("Vendor"), text("Model"));
    Some(Drive {
        id: text("Id").to_string(),
        name: name.trim().to_string(),
        ..Drive::default()
    })
}

fn nvme_drive(
    interfaces: &Interfaces,
    health: &Map<String, Value>,
    details: &HashMap<String, u64>,
) -> Option<Drive> {
    if !was_read(health) {
        return None;
    }
    let warnings = health.get("SmartCriticalWarning").and_then(Value::as_array);
    let says_it_is_failing = warnings
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|warning| warning != ONLY_HOT);
    let spare = details.get("avail_spare").zip(details.get("spare_thresh"));
    let out_of_spare = spare.is_some_and(|(left, limit)| {
        *limit > 0 && *limit < WHOLE_SPARE && *left < WHOLE_SPARE && left <= limit
    });
    Some(Drive {
        says_it_is_failing,
        out_of_spare,
        errors: details.get("media_errors").copied(),
        worn: details.get("percent_used").copied(),
        ..named(interfaces)?
    })
}

fn ata_drive(interfaces: &Interfaces, health: &Map<String, Value>) -> Option<Drive> {
    if !was_read(health) {
        return None;
    }
    Some(Drive {
        says_it_is_failing: health.get("SmartFailing").and_then(Value::as_bool) == Some(true),
        out_of_spare: false,
        errors: health.get("SmartNumBadSectors").and_then(Value::as_u64),
        ..named(interfaces)?
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(value: &Value) -> Map<String, Value> {
        value.as_object().expect("an object").clone()
    }

    fn a_drive() -> Interfaces {
        let about = json!({"Id": "Maker-Disk-1", "Vendor": "", "Model": "Maker Disk"});
        Interfaces::from([(DRIVE.to_string(), object(&about))])
    }

    fn nvme(warnings: &[&str], left: u64, limit: u64) -> Drive {
        let health = object(&json!({"SmartUpdated": 9, "SmartCriticalWarning": warnings}));
        let details = HashMap::from([
            ("avail_spare".to_string(), left),
            ("spare_thresh".to_string(), limit),
            ("media_errors".to_string(), 3),
        ]);
        nvme_drive(&a_drive(), &health, &details).expect("a drive")
    }

    #[test]
    fn an_nvme_drive_fails_by_its_own_warning_and_not_by_being_hot() {
        assert!(nvme(&["degraded"], 100, 5).says_it_is_failing);
        assert!(nvme(&["temperature", "readonly"], 100, 5).says_it_is_failing);
        assert!(!nvme(&["temperature"], 100, 5).says_it_is_failing);
        assert!(!nvme(&[], 100, 5).says_it_is_failing);
        assert_eq!(nvme(&[], 100, 5).errors, Some(3));
        assert_eq!(nvme(&[], 100, 5).name, "Maker Disk");
    }

    #[test]
    fn spare_at_its_limit_counts_and_limits_that_make_no_sense_do_not() {
        assert!(nvme(&[], 5, 5).out_of_spare);
        assert!(nvme(&[], 0, 10).out_of_spare);
        assert!(!nvme(&[], 6, 5).out_of_spare);
        assert!(!nvme(&[], 0, 0).out_of_spare);
        assert!(!nvme(&[], 100, 100).out_of_spare);
    }

    #[test]
    fn an_ata_drive_says_it_itself_and_a_drive_nobody_read_says_nothing() {
        let read = json!({"SmartUpdated": 9, "SmartFailing": true, "SmartNumBadSectors": 8});
        let drive = ata_drive(&a_drive(), &object(&read)).expect("a drive");
        assert!(drive.says_it_is_failing);
        assert_eq!(drive.errors, Some(8));
        let unknown = json!({"SmartUpdated": 9, "SmartFailing": false, "SmartNumBadSectors": -1});
        let drive = ata_drive(&a_drive(), &object(&unknown)).expect("a drive");
        assert_eq!(drive.errors, None);
        let unread = json!({"SmartUpdated": 0, "SmartFailing": true});
        assert_eq!(ata_drive(&a_drive(), &object(&unread)), None);
    }

    #[test]
    fn drives_that_share_an_id_or_have_none_go_by_their_path() {
        let drive = |path: &str, id: &str| {
            let drive = Drive {
                id: id.to_string(),
                ..Drive::default()
            };
            (path.to_string(), drive)
        };
        let drives = told_apart(vec![
            drive("/a", "same"),
            drive("/b", "same"),
            drive("/c", ""),
            drive("/d", "own"),
        ]);
        let ids: Vec<String> = drives.into_iter().map(|drive| drive.id).collect();
        assert_eq!(ids, ["/a", "/b", "/c", "own"]);
    }
}
