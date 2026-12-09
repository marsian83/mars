use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use super::cgroup;
use super::drm_client::ClientKey;
use super::drm_client::Descriptor;
use super::drm_client::DrmClient;
use super::drm_client::busy_share;
use super::drm_client::drm_descriptors;
use super::drm_client::open_descriptor_count;
use super::drm_client::read_client;
use super::drm_client::resident_bytes;
use super::drm_client::resident_bytes_shared_once;
use super::layout::Places;
use super::layout::Window;
use super::process::ProcessReading;
use super::row::Row;
use super::row::RowKind;
use super::smoothing::Smoothed;
use crate::util::process_name::process_name;
use crate::util::unit_name::plain_name;

const HEAVY_PROCESS_SHARE: f64 = 0.01;
const HEAVY_PROCESS_BYTES: u64 = 100 << 20;
const PROCESS_ID: &str = "process/";
const UNIT_ID: &str = "unit/";
const FULLY_BUSY: f64 = 1.0;
const RESCAN_DESCRIPTORS: Duration = Duration::from_mins(1);
const RESCAN_CHANGED_DESCRIPTORS: Duration = Duration::from_secs(10);
const RESCANS_PER_TICK: usize = 8;
const NEW_SCANS_PER_TICK: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Levels {
    Read,
    Keep,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Usage {
    pub cpu_share: f64,
    pub memory_bytes: u64,
    pub gpu_share: f64,
    pub gpu_memory_bytes: u64,
    pub cpu_seconds: f64,
    pub gpu_busy_seconds: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum ChildKind {
    Account,
    Window { address: String },
    Process,
    Unit,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ChildSample {
    pub id: String,
    pub kind: ChildKind,
    pub name: String,
    pub usage: Usage,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct RowSample {
    pub usage: Usage,
    pub children: Vec<ChildSample>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Sample {
    pub rows: Vec<RowSample>,
    pub gpu_share: f64,
    pub gpu_memory_bytes: u64,
    pub elapsed: Duration,
}

#[derive(Clone, Copy, Debug, Default)]
struct GpuUse {
    share: f64,
    memory_bytes: u64,
}

struct Counted<'row> {
    id: &'row str,
    cgroups: &'row [PathBuf],
    elsewhere: &'row [PathBuf],
    pids: &'row [u32],
}

struct Measured {
    cpu_spent: Option<Duration>,
    memory_bytes: u64,
    gpu: GpuUse,
}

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

struct ScannedDescriptors {
    descriptors: Vec<Descriptor>,
    descriptor_count: u64,
    scanned: Instant,
}

impl ScannedDescriptors {
    fn is_stale(&self, descriptor_count: u64, now: Instant) -> bool {
        let wait = if self.descriptor_count == descriptor_count {
            RESCAN_DESCRIPTORS
        } else {
            RESCAN_CHANGED_DESCRIPTORS
        };
        now.saturating_duration_since(self.scanned) >= wait
    }
}

#[derive(Default)]
struct CpuReadings {
    spent: Duration,
    compared: bool,
    new_cgroup: bool,
}

impl CpuReadings {
    fn spent_less(&self, elsewhere: &CpuReadings) -> Option<Duration> {
        let known = (self.compared || !self.new_cgroup) && !elsewhere.new_cgroup;
        known.then(|| self.spent.saturating_sub(elsewhere.spent))
    }
}

struct StaleScan {
    pid: u32,
    descriptor_count: u64,
    scanned: Instant,
}

struct ProcessMark {
    cpu_time: Duration,
    clients: HashMap<ClientKey, DrmClient>,
    at: Instant,
}

struct UnitMark {
    cpu_time: Duration,
    at: Instant,
}

struct Tick {
    now: Instant,
    elapsed: Duration,
    levels: Levels,
    gpu_span: Duration,
    new_scans_left: usize,
    stale_scans: Vec<StaleScan>,
    pid_clients: HashMap<u32, Vec<DrmClient>>,
    seen_clients: HashMap<ClientKey, DrmClient>,
    read_clients: HashMap<ClientKey, DrmClient>,
    cpu_times: HashMap<PathBuf, Duration>,
    smoothed: HashMap<String, Smoothed>,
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

    fn heavy_children(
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

    fn clients_of_pids(&mut self, tick: &mut Tick, pids: &[u32]) -> BTreeMap<ClientKey, DrmClient> {
        let mut clients = BTreeMap::new();
        for pid in pids {
            if !tick.pid_clients.contains_key(pid) {
                let read = self.read_clients(tick, *pid);
                tick.pid_clients.insert(*pid, read);
            }
            let of_pid = &tick.pid_clients[pid];
            for client in of_pid {
                clients
                    .entry(client.key.clone())
                    .or_insert_with(|| client.clone());
            }
        }
        for (key, client) in &clients {
            tick.seen_clients
                .entry(key.clone())
                .or_insert_with(|| client.clone());
        }
        clients
    }

    fn scan_descriptors_when_due(&mut self, tick: &mut Tick, pid: u32) {
        let descriptor_count = open_descriptor_count(&self.places.proc, pid);
        let Some(known) = self.drm_descriptors.get(&pid) else {
            if tick.new_scans_left > 0 {
                tick.new_scans_left -= 1;
                self.scan_descriptors(pid, descriptor_count, tick.now);
            }
            return;
        };
        if known.is_stale(descriptor_count, tick.now) {
            tick.stale_scans.push(StaleScan {
                pid,
                descriptor_count,
                scanned: known.scanned,
            });
        }
    }

    fn rescan_the_stalest(&mut self, tick: &mut Tick) {
        tick.stale_scans.sort_unstable_by_key(|stale| stale.scanned);
        for stale in tick.stale_scans.iter().take(RESCANS_PER_TICK) {
            self.scan_descriptors(stale.pid, stale.descriptor_count, tick.now);
        }
    }

    fn scan_descriptors(&mut self, pid: u32, descriptor_count: u64, now: Instant) {
        let scanned = ScannedDescriptors {
            descriptors: drm_descriptors(&self.places.proc, pid),
            descriptor_count,
            scanned: now,
        };
        self.drm_descriptors.insert(pid, scanned);
    }

    fn read_clients(&mut self, tick: &mut Tick, pid: u32) -> Vec<DrmClient> {
        self.scan_descriptors_when_due(tick, pid);
        let proc_root = &self.places.proc;
        let Some(scanned) = self.drm_descriptors.get(&pid) else {
            return Vec::new();
        };
        let mut clients = Vec::new();
        for descriptor in &scanned.descriptors {
            if let Some(client) = tick.read_clients.get(&descriptor.key) {
                clients.push(client.clone());
            } else if let Some(client) = read_client(proc_root, pid, &descriptor.name) {
                tick.read_clients
                    .insert(descriptor.key.clone(), client.clone());
                clients.push(client);
            }
        }
        clients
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

    fn busy_units(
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

    fn heavy_processes(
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

fn process_usage(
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

fn cpu_time_this_tick(tick: &mut Tick, cgroup: &Path) -> Option<Duration> {
    if let Some(read) = tick.cpu_times.get(cgroup) {
        return Some(*read);
    }
    let read = cgroup::cpu_time(cgroup)?;
    tick.cpu_times.insert(cgroup.to_path_buf(), read);
    Some(read)
}

fn private_memory_bytes(cgroups: &[PathBuf]) -> u64 {
    cgroups
        .iter()
        .map(|cgroup| cgroup::private_memory_bytes(cgroup))
        .sum()
}

fn unit_cpu_share(now: &UnitMark, earlier: &UnitMark, threads: u32) -> f64 {
    let span = now.at.saturating_duration_since(earlier.at);
    if span.is_zero() {
        return 0.0;
    }
    let spent = now.cpu_time.saturating_sub(earlier.cpu_time);
    (spent.as_secs_f64() / (span.as_secs_f64() * f64::from(threads))).min(FULLY_BUSY)
}

fn units_counted_here(slice: &Path, counted_elsewhere: &[PathBuf]) -> Vec<PathBuf> {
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

fn new_scans_allowed(first_read: bool) -> usize {
    if first_read {
        usize::MAX
    } else {
        NEW_SCANS_PER_TICK
    }
}

fn window_children(windows: &[Window], pids: &[u32]) -> Vec<ChildSample> {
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

#[cfg(test)]
mod tests;
