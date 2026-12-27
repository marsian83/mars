use std::fs;
use std::path::Path;

use serde_json::Value;
use serde_json::json;

use super::graphics::{self, Graphics};
use super::machine::{Firmware, Machine};
use super::processor::Processor;
use crate::modules::activity::summary::{core_and_thread_counts, cpu_model};
use crate::util::disk_space::DiskSpace;
use crate::util::memory_info::MemoryBytes;
use crate::util::sysfs;

const CPUINFO: &str = "/proc/cpuinfo";
const MEMORY_BLOCKS: &str = "/sys/devices/system/memory";
const MEMORY_BLOCK_PREFIX: &str = "memory";
const MEMORY_BLOCK_SIZE: &str = "block_size_bytes";
const MEMORY_BLOCK_SIZE_RADIX: u32 = 16;
const ONLINE: &str = "1";

pub(super) struct Hardware {
    pub(super) machine: Option<Machine>,
    pub(super) firmware: Option<Firmware>,
    pub(super) processor: Processor,
    cores: usize,
    pub(super) graphics: Vec<Graphics>,
    pub(super) memory_bytes: u64,
    disk: DiskSpace,
}

impl Hardware {
    #[must_use]
    pub(super) fn read(root: &Path) -> Hardware {
        let cpuinfo = fs::read_to_string(CPUINFO).unwrap_or_default();
        let (cores, _threads) = core_and_thread_counts(&cpuinfo);
        Hardware {
            machine: Machine::read(root),
            firmware: Firmware::read(root),
            processor: Processor::of(&cpu_model(&cpuinfo)),
            cores,
            graphics: graphics::read(root),
            memory_bytes: installed_memory(Path::new(MEMORY_BLOCKS))
                .unwrap_or_else(|| MemoryBytes::read().total),
            disk: DiskSpace::of_the_system(),
        }
    }

    #[must_use]
    pub(super) fn to_json(&self) -> Value {
        let graphics: Vec<Value> = self
            .graphics
            .iter()
            .map(|chip| json!({"name": chip.name, "maker": chip.maker, "built_in": chip.built_in}))
            .collect();
        json!({
            "device": self.machine.as_ref().map(|machine| {
                json!({"name": machine.name, "is_board": machine.is_board})
            }),
            "firmware": self.firmware.as_ref().map(|firmware| {
                json!({"version": firmware.version, "month": firmware.month})
            }),
            "processor": {
                "name": self.processor.name,
                "maker": self.processor.maker,
                "cores": self.cores,
            },
            "graphics": graphics,
            "memory_bytes": self.memory_bytes,
            "disk": {"total": self.disk.total, "free": self.disk.free},
        })
    }
}

fn installed_memory(blocks: &Path) -> Option<u64> {
    let block_size = sysfs::text(&blocks.join(MEMORY_BLOCK_SIZE))?;
    let block_bytes = u64::from_str_radix(&block_size, MEMORY_BLOCK_SIZE_RADIX).ok()?;
    let online = fs::read_dir(blocks)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| is_memory_block(&entry.file_name().to_string_lossy()))
        .filter(|entry| sysfs::text(&entry.path().join("online")).as_deref() == Some(ONLINE))
        .count();
    let online = u64::try_from(online).ok()?;
    (online > 0).then_some(online * block_bytes)
}

fn is_memory_block(name: &str) -> bool {
    name.strip_prefix(MEMORY_BLOCK_PREFIX)
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbered_memory_folders_are_blocks() {
        assert!(is_memory_block("memory12"));
        assert!(!is_memory_block("memory"));
        assert!(!is_memory_block("memory_tier"));
    }
}
