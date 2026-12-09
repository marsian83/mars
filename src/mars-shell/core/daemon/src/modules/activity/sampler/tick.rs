use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use super::super::cgroup;
use super::super::drm_client::ClientKey;
use super::super::drm_client::DrmClient;
use super::super::smoothing::Smoothed;
use super::descriptors::StaleScan;
use super::types::Levels;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct GpuUse {
    pub(super) share: f64,
    pub(super) memory_bytes: u64,
}

pub(super) struct Counted<'row> {
    pub(super) id: &'row str,
    pub(super) cgroups: &'row [PathBuf],
    pub(super) elsewhere: &'row [PathBuf],
    pub(super) pids: &'row [u32],
}

pub(super) struct Measured {
    pub(super) cpu_spent: Option<Duration>,
    pub(super) memory_bytes: u64,
    pub(super) gpu: GpuUse,
}

#[derive(Default)]
pub(super) struct CpuReadings {
    pub(super) spent: Duration,
    pub(super) compared: bool,
    pub(super) new_cgroup: bool,
}

impl CpuReadings {
    pub(super) fn spent_less(&self, elsewhere: &CpuReadings) -> Option<Duration> {
        let known = (self.compared || !self.new_cgroup) && !elsewhere.new_cgroup;
        known.then(|| self.spent.saturating_sub(elsewhere.spent))
    }
}

pub(super) struct Tick {
    pub(super) now: Instant,
    pub(super) elapsed: Duration,
    pub(super) levels: Levels,
    pub(super) gpu_span: Duration,
    pub(super) new_scans_left: usize,
    pub(super) stale_scans: Vec<StaleScan>,
    pub(super) pid_clients: HashMap<u32, Vec<DrmClient>>,
    pub(super) seen_clients: HashMap<ClientKey, DrmClient>,
    pub(super) read_clients: HashMap<ClientKey, DrmClient>,
    pub(super) cpu_times: HashMap<PathBuf, Duration>,
    pub(super) smoothed: HashMap<String, Smoothed>,
}

pub(super) fn cpu_time_this_tick(tick: &mut Tick, cgroup: &Path) -> Option<Duration> {
    if let Some(read) = tick.cpu_times.get(cgroup) {
        return Some(*read);
    }
    let read = cgroup::cpu_time(cgroup)?;
    tick.cpu_times.insert(cgroup.to_path_buf(), read);
    Some(read)
}

pub(super) fn private_memory_bytes(cgroups: &[PathBuf]) -> u64 {
    cgroups
        .iter()
        .map(|cgroup| cgroup::private_memory_bytes(cgroup))
        .sum()
}
