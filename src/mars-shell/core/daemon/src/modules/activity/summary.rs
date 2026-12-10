use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use serde_json::Value;
use serde_json::json;

use super::history::History;
use super::sampler::Sample;
use super::throughput::Rates;
use crate::util::battery;
use crate::util::battery::Batteries;
use crate::util::memory_info::MemoryBytes;
use crate::util::sysfs;

pub const PCI_IDS: &str = "/usr/share/hwdata/pci.ids";
const GPUS: &str = "/sys/class/drm";
const GPU_PREFIX: &str = "card";
const NPUS: &str = "/sys/class/accel";
const BLOCK_DEVICES: &str = "/sys/dev/block";
const ROOT: &str = "/";
const FULL_SHARE: f64 = 100.0;
const IDLE_FIELDS: [usize; 2] = [3, 4];
const COUNTED_CPU_FIELDS: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Specs {
    pub cpu_model: String,
    pub cores: usize,
    pub threads: usize,
    pub gpus: Vec<String>,
    pub npu: Option<String>,
    pub disk_model: String,
    pub screen: Value,
}

impl Specs {
    #[must_use]
    pub fn read(screen: Value) -> Specs {
        let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let pci_ids = fs::read_to_string(PCI_IDS).unwrap_or_default();
        let (cores, threads) = core_and_thread_counts(&cpuinfo);
        Specs {
            cpu_model: cpu_model(&cpuinfo),
            cores,
            threads,
            gpus: pci_devices(Path::new(GPUS), GPU_PREFIX)
                .iter()
                .filter_map(|device| pci_name(device, &pci_ids))
                .collect(),
            npu: first_pci_name(Path::new(NPUS), "accel", &pci_ids),
            disk_model: root_disk_model().unwrap_or_default(),
            screen,
        }
    }
}

#[must_use]
pub fn cpu_model(cpuinfo: &str) -> String {
    cpuinfo
        .lines()
        .find_map(|line| line.strip_prefix("model name")?.split_once(':'))
        .map(|(_, model)| model.trim().to_string())
        .unwrap_or_default()
}

#[must_use]
pub(super) fn core_and_thread_counts(cpuinfo: &str) -> (usize, usize) {
    let mut cores = HashSet::new();
    let mut threads = 0;
    let mut package = "";
    for line in cpuinfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "processor" => threads += 1,
            "physical id" => package = value.trim(),
            "core id" => {
                cores.insert((package, value.trim()));
            }
            _ => {}
        }
    }
    (cores.len().max(1).min(threads.max(1)), threads)
}

fn first_pci_name(class: &Path, prefix: &str, pci_ids: &str) -> Option<String> {
    pci_name(pci_devices(class, prefix).first()?, pci_ids)
}

#[must_use]
fn pci_devices(class: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(class) else {
        return Vec::new();
    };
    let mut devices: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            name.strip_prefix(prefix)
                .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|entry| entry.path().join("device"))
        .collect();
    devices.sort();
    devices
}

#[must_use]
fn pci_name(device: &Path, pci_ids: &str) -> Option<String> {
    let id = |name: &str| {
        sysfs::text(&device.join(name)).map(|id| id.trim_start_matches("0x").to_string())
    };
    pci_device_name(pci_ids, &id("vendor")?, &id("device")?)
}

#[must_use]
pub fn pci_device_name(pci_ids: &str, vendor: &str, device: &str) -> Option<String> {
    let mut in_vendor = false;
    for line in pci_ids
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        if !line.starts_with('\t') {
            in_vendor = line.starts_with(vendor);
            continue;
        }
        let Some(entry) = line.strip_prefix('\t').filter(|_| in_vendor) else {
            continue;
        };
        if let Some(name) = entry
            .strip_prefix(device)
            .and_then(|rest| rest.strip_prefix("  "))
        {
            return Some(name.trim().to_string());
        }
    }
    None
}

fn root_disk_model() -> Option<String> {
    let device = rustix::fs::stat(ROOT).ok()?.st_dev;
    let (major, minor) = (rustix::fs::major(device), rustix::fs::minor(device));
    let block = fs::canonicalize(Path::new(BLOCK_DEVICES).join(format!("{major}:{minor}"))).ok()?;
    let disk = if block.join("partition").exists() {
        block.parent()?.to_path_buf()
    } else {
        block
    };
    sysfs::text(&disk.join("device/model"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CpuTimes {
    busy: u64,
    total: u64,
}

impl CpuTimes {
    #[must_use]
    pub(super) fn read() -> Option<CpuTimes> {
        CpuTimes::parse(&fs::read_to_string("/proc/stat").ok()?)
    }

    #[must_use]
    pub(super) fn parse(stat: &str) -> Option<CpuTimes> {
        let line = stat.lines().find(|line| line.starts_with("cpu "))?;
        let fields: Vec<u64> = line
            .split_whitespace()
            .skip(1)
            .take(COUNTED_CPU_FIELDS)
            .filter_map(|field| field.parse().ok())
            .collect();
        let total: u64 = fields.iter().sum();
        let idle: u64 = IDLE_FIELDS
            .iter()
            .filter_map(|index| fields.get(*index))
            .sum();
        Some(CpuTimes {
            busy: total - idle,
            total,
        })
    }

    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "jiffy deltas over a second are small"
    )]
    pub(super) fn percent_since(self, earlier: CpuTimes) -> f64 {
        let total = self.total.saturating_sub(earlier.total);
        if total == 0 {
            return 0.0;
        }
        self.busy.saturating_sub(earlier.busy) as f64 / total as f64 * FULL_SHARE
    }
}

#[must_use]
pub(super) fn battery_json(power_supplies: &Path) -> Value {
    let Some(batteries) = Batteries::read(power_supplies) else {
        return Value::Null;
    };
    json!({
        "percent": batteries.percent(),
        "health_percent": batteries.gauge().health_percent(),
        "cycles": batteries.most_cycles(),
        "charging": batteries.status() == battery::CHARGING,
    })
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Live<'tick> {
    pub cpu_percent: f64,
    pub celsius: Option<f64>,
    pub ghz: Option<f64>,
    pub memory: MemoryBytes,
    pub rates: Option<Rates>,
    pub history: &'tick History,
}

#[must_use]
pub(super) fn summary_json(specs: &Specs, live: &Live<'_>, sample: &Sample) -> Value {
    let mut memory = live.memory.to_json();
    memory["last_minute"] = live.history.memory.to_json();
    json!({
        "cpu": {
            "model": specs.cpu_model,
            "cores": specs.cores,
            "threads": specs.threads,
            "percent": live.cpu_percent,
            "celsius": live.celsius,
            "ghz": live.ghz,
            "last_minute": live.history.cpu.to_json(),
        },
        "memory": memory,
        "gpu": {
            "name": specs.gpus.first().cloned().unwrap_or_default(),
            "busy_percent": sample.gpu_share * FULL_SHARE,
            "memory_bytes": sample.gpu_memory_bytes,
            "last_minute": live.history.gpu.to_json(),
        },
        "npu": specs.npu.as_ref().map(|name| json!({"name": name})),
        "disk": disk_json(&specs.disk_model, live.rates),
        "network": network_json(live.rates),
        "battery": battery_json(Path::new(battery::POWER_SUPPLIES)),
        "screen": specs.screen,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RootSpace {
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

impl RootSpace {
    #[must_use]
    pub fn read() -> RootSpace {
        rustix::fs::statvfs(ROOT)
            .map(|stats| {
                let block = stats.f_frsize;
                RootSpace {
                    total: stats.f_blocks * block,
                    used: (stats.f_blocks - stats.f_bfree) * block,
                    free: stats.f_bavail * block,
                }
            })
            .unwrap_or_default()
    }
}

fn disk_json(model: &str, rates: Option<Rates>) -> Value {
    let space = RootSpace::read();
    json!({
        "model": model,
        "total_bytes": space.total,
        "used_bytes": space.used,
        "bytes_per_second": rates.map(|rates| rates.disk_bytes_per_second),
    })
}

fn network_json(rates: Option<Rates>) -> Value {
    let Some(traffic) = rates.and_then(|rates| rates.network) else {
        return Value::Null;
    };
    json!({
        "down_bytes_per_second": traffic.down_bytes_per_second,
        "up_bytes_per_second": traffic.up_bytes_per_second,
    })
}

#[must_use]
pub(super) fn screen_json(monitors: &Value) -> Value {
    let all = monitors.as_array().map(Vec::as_slice).unwrap_or_default();
    let internal = all.iter().find(|monitor| {
        monitor["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("eDP"))
    });
    let Some(screen) = internal.or_else(|| all.first()) else {
        return Value::Null;
    };
    json!({
        "name": screen["description"].as_str().or_else(|| screen["name"].as_str()).unwrap_or_default(),
        "width": screen["width"],
        "height": screen["height"],
        "refresh_hz": screen["refreshRate"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpuinfo_gives_model_cores_and_threads() {
        let cpuinfo = "processor\t: 0\nmodel name\t: Intel(R) Core(TM) Ultra 7 258V\nphysical id\t: 0\ncore id\t: 0\n\n\
                       processor\t: 1\nmodel name\t: Intel(R) Core(TM) Ultra 7 258V\nphysical id\t: 0\ncore id\t: 0\n\n\
                       processor\t: 2\nphysical id\t: 0\ncore id\t: 4\n";
        assert_eq!(cpu_model(cpuinfo), "Intel(R) Core(TM) Ultra 7 258V");
        assert_eq!(core_and_thread_counts(cpuinfo), (2, 3));
    }

    #[test]
    fn a_pci_name_is_found_under_its_vendor_only() {
        let ids = "1002  AMD\n\t64a0  Not this one\n8086  Intel Corporation\n# a note\n\t643e  Some NPU\n\t64a0  Arc Graphics 130V/140V GPU\n\t\t1234 5678  Subsystem\n";
        assert_eq!(
            pci_device_name(ids, "8086", "64a0").as_deref(),
            Some("Arc Graphics 130V/140V GPU")
        );
        assert_eq!(pci_device_name(ids, "8086", "ffff"), None);
    }

    #[test]
    fn machine_cpu_busy_leaves_out_idle_and_iowait() {
        let before = CpuTimes::parse("cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 1 2 3\n").unwrap();
        let after = CpuTimes::parse("cpu  200 0 200 1300 300 0 0 0 0 0\n").unwrap();
        assert!((after.percent_since(before) - 20.0).abs() < 1e-9);
    }

    #[test]
    fn battery_health_is_full_over_design_charge() {
        let dir = std::env::temp_dir().join(format!("activity-battery-{}", std::process::id()));
        let battery = dir.join("BAT1");
        fs::create_dir_all(&battery).unwrap();
        for (name, value) in [
            ("capacity", "80"),
            ("charge_full", "3200000"),
            ("charge_full_design", "4000000"),
            ("cycle_count", "578"),
            ("status", "Charging"),
            ("type", "Battery"),
        ] {
            fs::write(battery.join(name), format!("{value}\n")).unwrap();
        }
        fs::create_dir_all(dir.join("ADP1")).unwrap();
        let shown = battery_json(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            shown,
            json!({"percent": 80, "health_percent": 80, "cycles": 578, "charging": true})
        );
    }
}
