use std::fs;
use std::path::Path;

use serde_json::Value;
use serde_json::json;

use crate::modules::activity::memory_info::MemoryBytes;
use crate::modules::activity::summary::{RootSpace, Specs};
use crate::util::sysfs;

const DMI: &str = "/sys/class/dmi/id";
const MEMORY_BLOCKS: &str = "/sys/devices/system/memory";
const MEMORY_BLOCK_PREFIX: &str = "memory";
const MEMORY_BLOCK_SIZE: &str = "block_size_bytes";
const MEMORY_BLOCK_SIZE_RADIX: u32 = 16;
const ONLINE: &str = "1";
const TRADEMARKS: [&str; 3] = ["(R)", "(TM)", "(tm)"];
const PLACEHOLDERS: [&str; 14] = [
    "to be filled by o.e.m.",
    "system product name",
    "system version",
    "default string",
    "not applicable",
    "not specified",
    "type1productconfigid",
    "o.e.m.",
    "oem",
    "none",
    "invalid",
    "unknown",
    "0123456789",
    "x.x",
];

pub(super) struct Hardware {
    device: Option<String>,
    processor: String,
    cores: usize,
    graphics: Vec<String>,
    memory_bytes: u64,
    disk: RootSpace,
}

impl Hardware {
    #[must_use]
    pub(super) fn read() -> Hardware {
        let specs = Specs::read(Value::Null);
        Hardware {
            device: device_name(Path::new(DMI)),
            processor: without_trademarks(&specs.cpu_model),
            cores: specs.cores,
            graphics: specs
                .gpus
                .iter()
                .map(|name| marketing_name(name).to_string())
                .collect(),
            memory_bytes: installed_memory(Path::new(MEMORY_BLOCKS))
                .unwrap_or_else(|| MemoryBytes::read().total),
            disk: RootSpace::read(),
        }
    }

    #[must_use]
    pub(super) fn to_json(&self) -> Value {
        json!({
            "device": self.device,
            "processor": self.processor,
            "cores": self.cores,
            "graphics": self.graphics,
            "memory_bytes": self.memory_bytes,
            "disk": {"total": self.disk.total, "free": self.disk.free},
        })
    }
}

fn device_name(dmi: &Path) -> Option<String> {
    let field = |name: &str| sysfs::text(&dmi.join(name)).filter(|value| !is_placeholder(value));
    more_descriptive(field("product_family"), field("product_name")).or_else(|| field("board_name"))
}

fn is_placeholder(value: &str) -> bool {
    let lowered = value.trim().to_lowercase();
    lowered.is_empty() || PLACEHOLDERS.contains(&lowered.as_str())
}

fn more_descriptive(family: Option<String>, model: Option<String>) -> Option<String> {
    match (family, model) {
        (Some(family), Some(model)) if word_count(&family) > word_count(&model) => Some(family),
        (family, model) => model.or(family),
    }
}

fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

#[must_use]
pub fn without_trademarks(model: &str) -> String {
    let mut plain = model.to_string();
    for mark in TRADEMARKS {
        plain = plain.replace(mark, " ");
    }
    let words: Vec<&str> = plain.split_whitespace().collect();
    words.join(" ")
}

#[must_use]
pub fn marketing_name(pci_name: &str) -> &str {
    pci_name
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map_or(pci_name, |(inside, _)| inside.trim())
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
    fn placeholder_strings_name_no_device() {
        assert!(is_placeholder("To be filled by O.E.M."));
        assert!(is_placeholder(" System Product Name "));
        assert!(is_placeholder(""));
        assert!(!is_placeholder("Aurora Book 14"));
    }

    #[test]
    fn family_wins_over_a_bare_model_number() {
        let shown = more_descriptive(Some("Aurora Book 14".into()), Some("AB14X".into()));
        assert_eq!(shown.as_deref(), Some("Aurora Book 14"));
    }

    #[test]
    fn model_wins_over_a_shorter_family() {
        let shown = more_descriptive(Some("Aurora".into()), Some("Aurora 13 9310".into()));
        assert_eq!(shown.as_deref(), Some("Aurora 13 9310"));
    }

    #[test]
    fn a_missing_family_leaves_the_model() {
        let shown = more_descriptive(None, Some("AB14X".into()));
        assert_eq!(shown.as_deref(), Some("AB14X"));
    }

    #[test]
    fn processor_loses_trademark_marks() {
        assert_eq!(
            without_trademarks("Intel(R) Core(TM) i5-1135G7 @ 2.40GHz"),
            "Intel Core i5-1135G7 @ 2.40GHz"
        );
    }

    #[test]
    fn graphics_name_is_the_bracketed_one() {
        assert_eq!(
            marketing_name("AB107M [Vivid 4060 / Mobile]"),
            "Vivid 4060 / Mobile"
        );
        assert_eq!(
            marketing_name("Arc Graphics 130V GPU"),
            "Arc Graphics 130V GPU"
        );
    }

    #[test]
    fn only_numbered_memory_folders_are_blocks() {
        assert!(is_memory_block("memory12"));
        assert!(!is_memory_block("memory"));
        assert!(!is_memory_block("memory_tier"));
    }
}
