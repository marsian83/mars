use std::fs;

use serde_json::Value;
use serde_json::json;

const MEMINFO: &str = "/proc/meminfo";
const BYTES_PER_KIB: u64 = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryBytes {
    pub total: u64,
    pub available: u64,
    pub used: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

impl MemoryBytes {
    #[must_use]
    pub fn read() -> MemoryBytes {
        MemoryBytes::parse(&fs::read_to_string(MEMINFO).unwrap_or_default())
    }

    #[must_use]
    pub fn parse(meminfo: &str) -> MemoryBytes {
        let bytes = |key: &str| -> u64 {
            meminfo
                .lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
                .and_then(|value| value.split_whitespace().next()?.parse().ok())
                .map_or(0, |kib: u64| kib * BYTES_PER_KIB)
        };
        let total = bytes("MemTotal");
        let available = bytes("MemAvailable");
        let swap_total = bytes("SwapTotal");
        MemoryBytes {
            total,
            available,
            used: total.saturating_sub(available),
            swap_total,
            swap_used: swap_total.saturating_sub(bytes("SwapFree")),
        }
    }

    #[must_use]
    pub fn used_share(self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        self.used as f64 / self.total as f64
    }

    #[must_use]
    pub fn to_json(self) -> Value {
        json!({
            "total_bytes": self.total,
            "used_bytes": self.used,
            "swap_total_bytes": self.swap_total,
            "swap_used_bytes": self.swap_used,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_memory_is_total_less_available() {
        let memory = MemoryBytes::parse(
            "MemTotal:       32000000 kB\nMemFree:  100 kB\nMemAvailable:   20000000 kB\n",
        );
        assert_eq!(memory.available, 20_000_000 * 1024);
        assert_eq!(memory.used, 12_000_000 * 1024);
        assert!((memory.used_share() - 0.375).abs() < 1e-9);
    }

    #[test]
    fn used_swap_is_total_less_free() {
        let memory = MemoryBytes::parse(
            "MemTotal: 1000 kB\nSwapCached: 5 kB\nSwapTotal:  8000 kB\nSwapFree:   6000 kB\n",
        );
        assert_eq!(memory.swap_total, 8000 * 1024);
        assert_eq!(memory.swap_used, 2000 * 1024);
    }

    #[test]
    fn a_machine_without_swap_shows_none_used() {
        let memory = MemoryBytes::parse("MemTotal: 1000 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n");
        assert_eq!(memory.swap_total, 0);
        assert_eq!(memory.swap_used, 0);
    }
}
