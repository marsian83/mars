use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use super::super::cgroup;
use super::super::drm_client::ClientKey;
use super::super::drm_client::DrmClient;
use super::super::drm_client::busy_share;
use super::super::drm_client::resident_bytes;
use super::super::layout::Window;
use super::super::process::ProcessReading;
use super::super::row::Row;
use super::super::row::RowKind;
use super::Sampler;
use super::tick::Tick;
use super::types::ChildKind;
use super::types::ChildSample;
use super::types::Usage;
use crate::util::process_name::process_name;
use crate::util::unit_name::plain_name;

pub(super) const HEAVY_PROCESS_SHARE: f64 = 0.01;
pub(super) const HEAVY_PROCESS_BYTES: u64 = 100 << 20;
pub(super) const PROCESS_ID: &str = "process/";
pub(super) const UNIT_ID: &str = "unit/";
pub(super) const FULLY_BUSY: f64 = 1.0;

pub(super) struct ProcessMark {
    pub(super) cpu_time: Duration,
    pub(super) clients: HashMap<ClientKey, DrmClient>,
    pub(super) at: Instant,
}

pub(super) struct UnitMark {
    pub(super) cpu_time: Duration,
    pub(super) at: Instant,
}

impl Sampler {
    pub(super) fn heavy_children(
        &mut self,
        tick: &Tick,
        row: &Row,
        usage: &Usage,
        windows: &[Window],
    ) -> Vec<ChildSample> {
        if row.kind == RowKind::App {
            return self.heavy_processes(tick, &row.pids, windows);
        }
        let Some(slice) = &row.busy_units_of else {
            return Vec::new();
        };
        if usage.cpu_share < HEAVY_PROCESS_SHARE {
            self.unit_marks.retain(|unit, _| !unit.starts_with(slice));
            return Vec::new();
        }
        self.busy_units(tick, slice, &row.counted_elsewhere)
    }

    pub(super) fn busy_units(
        &mut self,
        tick: &Tick,
        slice: &Path,
        counted_elsewhere: &[PathBuf],
    ) -> Vec<ChildSample> {
        let mut busy = Vec::new();
        let mut marks = HashMap::new();
        for unit in units_counted_here(slice, counted_elsewhere) {
            let (Some(name), Some(cpu_time)) = (
                unit.file_name().and_then(|name| name.to_str()),
                cgroup::cpu_time(&unit),
            ) else {
                continue;
            };
            let mark = UnitMark {
                cpu_time,
                at: tick.now,
            };
            let cpu_share = self
                .unit_marks
                .get(&unit)
                .map_or(0.0, |earlier| unit_cpu_share(&mark, earlier, self.threads));
            if cpu_share >= HEAVY_PROCESS_SHARE {
                busy.push(ChildSample {
                    id: format!("{UNIT_ID}{name}"),
                    kind: ChildKind::Unit,
                    name: plain_name(name),
                    usage: Usage {
                        cpu_share,
                        memory_bytes: cgroup::private_memory_bytes(&unit),
                        cpu_seconds: cpu_share
                            * f64::from(self.threads)
                            * tick.elapsed.as_secs_f64(),
                        ..Usage::default()
                    },
                });
            }
            marks.insert(unit, mark);
        }
        self.unit_marks.retain(|unit, _| !unit.starts_with(slice));
        self.unit_marks.extend(marks);
        busy
    }

    pub(super) fn heavy_processes(
        &mut self,
        tick: &Tick,
        pids: &[u32],
        windows: &[Window],
    ) -> Vec<ChildSample> {
        let window_pids: HashSet<u32> = windows.iter().map(|window| window.pid).collect();
        let mut heavy = Vec::new();
        for pid in pids.iter().filter(|pid| !window_pids.contains(pid)) {
            let Some(reading) = ProcessReading::of(&self.places.proc, *pid) else {
                continue;
            };
            let mark = ProcessMark {
                cpu_time: reading.cpu_time,
                clients: tick.pid_clients[pid]
                    .iter()
                    .map(|client| (client.key.clone(), client.clone()))
                    .collect(),
                at: tick.now,
            };
            let usage = process_usage(
                &mark,
                self.process_marks.get(pid),
                reading.memory_bytes,
                self.threads,
                tick.elapsed,
            );
            self.process_marks.insert(*pid, mark);
            if usage.cpu_share >= HEAVY_PROCESS_SHARE || usage.memory_bytes >= HEAVY_PROCESS_BYTES {
                heavy.push(ChildSample {
                    id: format!("{PROCESS_ID}{pid}"),
                    kind: ChildKind::Process,
                    name: process_name(&self.places.proc, *pid),
                    usage,
                });
            }
        }
        heavy
    }
}

pub(super) fn process_usage(
    now: &ProcessMark,
    earlier: Option<&ProcessMark>,
    memory_bytes: u64,
    threads: u32,
    tick: Duration,
) -> Usage {
    let gpu_memory_bytes = resident_bytes(now.clients.values());
    let unknown_rates = Usage {
        memory_bytes,
        gpu_memory_bytes,
        ..Usage::default()
    };
    let Some(earlier) = earlier else {
        return unknown_rates;
    };
    let span = now.at.saturating_duration_since(earlier.at);
    if span.is_zero() {
        return unknown_rates;
    }
    let threads = f64::from(threads);
    let cpu_spent = now.cpu_time.saturating_sub(earlier.cpu_time);
    let cpu_share = cpu_spent.as_secs_f64() / (span.as_secs_f64() * threads);
    let gpu_share = busy_share(now.clients.values(), &earlier.clients, span);
    let tick_seconds = tick.as_secs_f64();
    Usage {
        cpu_share,
        memory_bytes,
        gpu_share,
        gpu_memory_bytes,
        cpu_seconds: cpu_share * threads * tick_seconds,
        gpu_busy_seconds: gpu_share * tick_seconds,
    }
}

pub(super) fn unit_cpu_share(now: &UnitMark, earlier: &UnitMark, threads: u32) -> f64 {
    let span = now.at.saturating_duration_since(earlier.at);
    if span.is_zero() {
        return 0.0;
    }
    let spent = now.cpu_time.saturating_sub(earlier.cpu_time);
    (spent.as_secs_f64() / (span.as_secs_f64() * f64::from(threads))).min(FULLY_BUSY)
}

pub(super) fn units_counted_here(slice: &Path, counted_elsewhere: &[PathBuf]) -> Vec<PathBuf> {
    let mut units = Vec::new();
    for name in cgroup::child_cgroups(slice) {
        let unit = slice.join(name);
        if counted_elsewhere.contains(&unit) {
            continue;
        }
        if counted_elsewhere
            .iter()
            .any(|counted| counted.starts_with(&unit))
        {
            units.extend(units_counted_here(&unit, counted_elsewhere));
        } else {
            units.push(unit);
        }
    }
    units
}

pub(super) fn window_children(windows: &[Window], pids: &[u32]) -> Vec<ChildSample> {
    windows
        .iter()
        .filter(|window| pids.contains(&window.pid))
        .map(|window| ChildSample {
            id: window.address.clone(),
            kind: ChildKind::Window {
                address: window.address.clone(),
            },
            name: window.title.clone(),
            usage: Usage::default(),
        })
        .collect()
}
