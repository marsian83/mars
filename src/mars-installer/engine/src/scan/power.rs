use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

const LIVE_SUPPLIES: &str = "/sys/class/power_supply";
const TEST_HOOK_SUPPLIES: &str = "/run/mars-install/test-hooks/power_supply";
const MIN_BATTERY_PERCENT: u32 = 20;
const MAINS_TYPES: [&str; 8] = [
    "Mains",
    "USB",
    "USB_C",
    "USB_PD",
    "USB_PD_DRP",
    "USB_DCP",
    "USB_CDP",
    "USB_ACA",
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PowerRefusal {
    #[error("no charger is plugged in")]
    NoCharger,
    #[error("the battery is at {percent} %")]
    BatteryLow { percent: u32 },
    #[error("reading the power supplies: {0}")]
    Unreadable(String),
}

#[must_use]
pub fn live_power_supplies() -> PathBuf {
    let hook = Path::new(TEST_HOOK_SUPPLIES);
    if cfg!(feature = "test-hooks") && hook.is_dir() {
        hook.to_path_buf()
    } else {
        PathBuf::from(LIVE_SUPPLIES)
    }
}

pub fn mains_power(supplies: &Path) -> Result<(), PowerRefusal> {
    let unreadable = |error: io::Error| PowerRefusal::Unreadable(error.to_string());
    let entries = match fs::read_dir(supplies) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(unreadable(error)),
    };
    let mut charger_online = false;
    let mut battery: Option<u32> = None;
    for entry in entries {
        let dir = entry.map_err(unreadable)?.path();
        if read_trimmed(&dir.join("scope")).as_deref() == Some("Device") {
            continue;
        }
        let kind = read_trimmed(&dir.join("type"))
            .ok_or_else(|| PowerRefusal::Unreadable(format!("{} has no type", dir.display())))?;
        if kind == "Battery" {
            let percent = read_trimmed(&dir.join("capacity"))
                .and_then(|text| text.parse().ok())
                .ok_or_else(|| {
                    PowerRefusal::Unreadable(format!("{} has no capacity", dir.display()))
                })?;
            battery = Some(battery.map_or(percent, |lowest: u32| lowest.min(percent)));
        } else if MAINS_TYPES.contains(&kind.as_str()) {
            charger_online |= read_trimmed(&dir.join("online")).as_deref() == Some("1");
        }
    }
    match battery {
        None => Ok(()),
        Some(_) if !charger_online => Err(PowerRefusal::NoCharger),
        Some(percent) if percent < MIN_BATTERY_PERCENT => Err(PowerRefusal::BatteryLow { percent }),
        Some(_) => Ok(()),
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_owned())
}
