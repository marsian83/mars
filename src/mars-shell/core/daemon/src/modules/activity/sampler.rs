use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use super::drm_client::ClientKey;
use super::drm_client::DrmClient;
use super::drm_client::busy_share;
use super::drm_client::resident_bytes;
use super::drm_client::resident_bytes_shared_once;
use super::layout::Places;
use super::layout::Window;
use super::row::Row;
use super::row::RowKind;
use super::smoothing::Smoothed;
use descriptors::ScannedDescriptors;
use descriptors::new_scans_allowed;
use heavy::ProcessMark;
use heavy::UnitMark;
use heavy::window_children;
use tick::Counted;
use tick::CpuReadings;
use tick::GpuUse;
use tick::Measured;
use tick::Tick;
use tick::cpu_time_this_tick;
use tick::private_memory_bytes;

mod descriptors;
mod heavy;
mod tick;
mod types;

pub(super) use types::ChildKind;
pub(super) use types::ChildSample;
pub(super) use types::Levels;
pub(super) use types::RowSample;
pub(super) use types::Sample;
pub(super) use types::Usage;

pub(super) struct Sampler {
    places: Places,
    threads: u32,
    last_tick: Option<Instant>,
    cpu_times: HashMap<PathBuf, Duration>,
    smoothed: HashMap<String, Smoothed>,
    clients: HashMap<ClientKey, DrmClient>,
    clients_read: Option<Instant>,
    machine_gpu: GpuUse,
    gpu: HashMap<String, GpuUse>,
    drm_descriptors: HashMap<u32, ScannedDescriptors>,
    memory_bytes: HashMap<String, u64>,
    heavy_children: HashMap<String, Vec<ChildSample>>,
    process_marks: HashMap<u32, ProcessMark>,
    unit_marks: HashMap<PathBuf, UnitMark>,
}

impl Sampler {
    #[must_use]
    pub(super) fn new(places: Places, threads: u32) -> Sampler {
        Sampler {
            places,
            threads: threads.max(1),
            last_tick: None,
            cpu_times: HashMap::new(),
            smoothed: HashMap::new(),
            clients: HashMap::new(),
            clients_read: None,
            machine_gpu: GpuUse::default(),
            gpu: HashMap::new(),
            drm_descriptors: HashMap::new(),
            memory_bytes: HashMap::new(),
            heavy_children: HashMap::new(),
            process_marks: HashMap::new(),
            unit_marks: HashMap::new(),
        }
    }

    pub(super) fn sample(&mut self, rows: &[Row], windows: &[Window], levels: Levels) -> Sample {
        let now = Instant::now();
        let mut tick = Tick {
            now,
            elapsed: self.last_tick.map_or(Duration::ZERO, |last| now - last),
            levels,
            gpu_span: self.clients_read.map_or(Duration::ZERO, |read| now - read),
            new_scans_left: new_scans_allowed(self.clients_read.is_none()),
            stale_scans: Vec::new(),
            pid_clients: HashMap::new(),
            seen_clients: HashMap::new(),
            read_clients: HashMap::new(),
            cpu_times: HashMap::new(),
            smoothed: HashMap::new(),
        };
        if levels == Levels::Read {
            self.memory_bytes.clear();
            self.gpu.clear();
            self.heavy_children.clear();
        }
        let samples = rows
            .iter()
            .map(|row| self.row_sample(&mut tick, row, windows))
            .collect();
        if levels == Levels::Read {
            self.rescan_the_stalest(&mut tick);
            self.machine_gpu = GpuUse {
                share: busy_share(tick.seen_clients.values(), &self.clients, tick.gpu_span),
                memory_bytes: resident_bytes_shared_once(tick.seen_clients.values()),
            };
            self.clients_read = Some(now);
            self.clients = tick.seen_clients;
            self.drm_descriptors
                .retain(|pid, _| tick.pid_clients.contains_key(pid));
            self.process_marks
                .retain(|pid, _| tick.pid_clients.contains_key(pid));
        }
        self.last_tick = Some(now);
        self.smoothed = tick.smoothed;
        self.cpu_times = tick.cpu_times;
        Sample {
            rows: samples,
            gpu_share: self.machine_gpu.share,
            gpu_memory_bytes: self.machine_gpu.memory_bytes,
            elapsed: tick.elapsed,
        }
    }

    fn row_sample(&mut self, tick: &mut Tick, row: &Row, windows: &[Window]) -> RowSample {
        let measured = self.measure(
            tick,
            &Counted {
                id: &row.id,
                cgroups: &row.cgroups,
                elsewhere: &row.counted_elsewhere,
                pids: &row.pids,
            },
        );
        let usage = self.usage(tick, &row.id, &measured);
        let mut children: Vec<ChildSample> = row
            .accounts
            .iter()
            .map(|account| {
                let measured = self.measure(
                    tick,
                    &Counted {
                        id: &account.id,
                        cgroups: account.cgroup.as_slice(),
                        elsewhere: &[],
                        pids: &account.pids,
                    },
                );
                ChildSample {
                    id: account.id.clone(),
                    kind: ChildKind::Account,
                    name: account.name.clone(),
                    usage: self.usage(tick, &account.id, &measured),
                }
            })
            .collect();
        if row.kind == RowKind::App {
            children.extend(window_children(windows, &row.pids));
        }
        if tick.levels == Levels::Read {
            let heavy = self.heavy_children(tick, row, &usage, windows);
            if !heavy.is_empty() {
                self.heavy_children.insert(row.id.clone(), heavy);
            }
        }
        children.extend(
            self.heavy_children
                .get(&row.id)
                .into_iter()
                .flatten()
                .cloned(),
        );
        RowSample { usage, children }
    }

    fn measure(&mut self, tick: &mut Tick, counted: &Counted<'_>) -> Measured {
        let in_all = self.cpu_readings(tick, counted.cgroups);
        let elsewhere = self.cpu_readings(tick, counted.elsewhere);
        let cpu_spent = in_all.spent_less(&elsewhere);
        let memory_bytes = match tick.levels {
            Levels::Read => {
                let bytes = private_memory_bytes(counted.cgroups)
                    .saturating_sub(private_memory_bytes(counted.elsewhere));
                self.memory_bytes.insert(counted.id.to_string(), bytes);
                bytes
            }
            Levels::Keep => self.memory_bytes.get(counted.id).copied().unwrap_or(0),
        };
        let gpu = match tick.levels {
            Levels::Read => {
                let clients = self.clients_of_pids(tick, counted.pids);
                let gpu = GpuUse {
                    share: busy_share(clients.values(), &self.clients, tick.gpu_span),
                    memory_bytes: resident_bytes(clients.values()),
                };
                self.gpu.insert(counted.id.to_string(), gpu);
                gpu
            }
            Levels::Keep => self.gpu.get(counted.id).copied().unwrap_or_default(),
        };
        Measured {
            cpu_spent,
            memory_bytes,
            gpu,
        }
    }

    fn cpu_readings(&self, tick: &mut Tick, cgroups: &[PathBuf]) -> CpuReadings {
        let mut readings = CpuReadings::default();
        for cgroup in cgroups {
            let Some(now) = cpu_time_this_tick(tick, cgroup) else {
                continue;
            };
            match self.cpu_times.get(cgroup) {
                Some(before) => {
                    readings.spent += now.saturating_sub(*before);
                    readings.compared = true;
                }
                None => readings.new_cgroup = true,
            }
        }
        readings
    }

    fn usage(&mut self, tick: &mut Tick, id: &str, measured: &Measured) -> Usage {
        let elapsed_seconds = tick.elapsed.as_secs_f64();
        let every_thread_busy = elapsed_seconds * f64::from(self.threads);
        let mut mean = self.smoothed.remove(id).unwrap_or_default();
        let spent = measured.cpu_spent.filter(|_| !tick.elapsed.is_zero());
        let (cpu_shown, cpu_seconds) = match spent {
            Some(spent) => {
                let seconds = spent.as_secs_f64().min(every_thread_busy);
                (
                    mean.add(seconds / every_thread_busy, elapsed_seconds),
                    seconds,
                )
            }
            None => (mean.shown(), 0.0),
        };
        tick.smoothed.insert(id.to_string(), mean);
        let gpu_share = measured.gpu.share;
        Usage {
            cpu_share: cpu_shown,
            memory_bytes: measured.memory_bytes,
            gpu_share,
            gpu_memory_bytes: measured.gpu.memory_bytes,
            cpu_seconds,
            gpu_busy_seconds: gpu_share * elapsed_seconds,
        }
    }
}

#[cfg(test)]
mod tests;
