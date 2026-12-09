use std::collections::BTreeMap;
use std::time::Duration;
use std::time::Instant;

use super::super::drm_client::ClientKey;
use super::super::drm_client::Descriptor;
use super::super::drm_client::DrmClient;
use super::super::drm_client::drm_descriptors;
use super::super::drm_client::open_descriptor_count;
use super::super::drm_client::read_client;
use super::Sampler;
use super::tick::Tick;

pub(super) const RESCAN_DESCRIPTORS: Duration = Duration::from_mins(1);
pub(super) const RESCAN_CHANGED_DESCRIPTORS: Duration = Duration::from_secs(10);
pub(super) const RESCANS_PER_TICK: usize = 8;
pub(super) const NEW_SCANS_PER_TICK: usize = 12;

pub(super) struct ScannedDescriptors {
    pub(super) descriptors: Vec<Descriptor>,
    pub(super) descriptor_count: u64,
    pub(super) scanned: Instant,
}

impl ScannedDescriptors {
    pub(super) fn is_stale(&self, descriptor_count: u64, now: Instant) -> bool {
        let wait = if self.descriptor_count == descriptor_count {
            RESCAN_DESCRIPTORS
        } else {
            RESCAN_CHANGED_DESCRIPTORS
        };
        now.saturating_duration_since(self.scanned) >= wait
    }
}

pub(super) struct StaleScan {
    pub(super) pid: u32,
    pub(super) descriptor_count: u64,
    pub(super) scanned: Instant,
}

impl Sampler {
    pub(super) fn clients_of_pids(
        &mut self,
        tick: &mut Tick,
        pids: &[u32],
    ) -> BTreeMap<ClientKey, DrmClient> {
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

    pub(super) fn scan_descriptors_when_due(&mut self, tick: &mut Tick, pid: u32) {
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

    pub(super) fn rescan_the_stalest(&mut self, tick: &mut Tick) {
        tick.stale_scans.sort_unstable_by_key(|stale| stale.scanned);
        for stale in tick.stale_scans.iter().take(RESCANS_PER_TICK) {
            self.scan_descriptors(stale.pid, stale.descriptor_count, tick.now);
        }
    }

    pub(super) fn scan_descriptors(&mut self, pid: u32, descriptor_count: u64, now: Instant) {
        let scanned = ScannedDescriptors {
            descriptors: drm_descriptors(&self.places.proc, pid),
            descriptor_count,
            scanned: now,
        };
        self.drm_descriptors.insert(pid, scanned);
    }

    pub(super) fn read_clients(&mut self, tick: &mut Tick, pid: u32) -> Vec<DrmClient> {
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
}

pub(super) fn new_scans_allowed(first_read: bool) -> usize {
    if first_read {
        usize::MAX
    } else {
        NEW_SCANS_PER_TICK
    }
}
