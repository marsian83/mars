use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use serde::Deserialize;
use serde::Serialize;

use crate::live::run_to_end;
use crate::result_file;
use crate::result_file::ResultFileError;
use crate::runner::RealRunner;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::scan::SystemView;
use crate::steps::Argon2Cost;
use crate::steps::LuksCipher;
use crate::steps::format::SECTOR_BYTES;
use crate::steps::luks_dump::CRYPTSETUP;
use crate::steps::target::swap::ram_bytes;

pub const RESULT_FILE: &str = "luks.json";
const MEMINFO: &str = "/proc/meminfo";
const KDF: &str = "argon2id";
const ITER_TIME_MS: &str = "2000";
const BENCHMARK_TIMEOUT: Duration = Duration::from_secs(120);
const KIB: u64 = 1024;
const NORMAL_MEMORY_KIB: u64 = 1024 * 1024;
const SMALL_MACHINE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const FEWEST_ITERATIONS: u32 = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LuksCalibration {
    pub cipher: String,
    pub key_bits: u32,
    pub sector_bytes: u64,
    pub argon2: Option<MeasuredCost>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeasuredCost {
    pub iterations: u32,
    pub memory_kib: u32,
    pub parallel: u32,
}

impl MeasuredCost {
    fn reaches(self, memory_floor_kib: u64) -> bool {
        self.iterations >= FEWEST_ITERATIONS
            && u64::from(self.memory_kib) >= memory_floor_kib
            && self.parallel >= 1
    }
}

impl From<MeasuredCost> for Argon2Cost {
    fn from(measured: MeasuredCost) -> Self {
        Self {
            iterations: measured.iterations,
            memory_kib: measured.memory_kib,
            parallel: measured.parallel,
        }
    }
}

pub fn calibrate_luks(out_dir: &Path) -> anyhow::Result<()> {
    let cipher = LuksCipher::of_this_machine(&SystemView::live());
    let meminfo = fs::read_to_string(MEMINFO).context("reading the memory size")?;
    let ram = ram_bytes(&meminfo).context("the memory size is not in /proc/meminfo")?;
    let benchmark = ToolCall::new(
        CRYPTSETUP,
        &["benchmark", "--pbkdf", KDF, "--iter-time", ITER_TIME_MS],
        BENCHMARK_TIMEOUT,
    );
    let output = run_to_end(RealRunner.run(&benchmark))?.context("running cryptsetup benchmark")?;
    let argon2 = output
        .succeeded()
        .then(|| measured_cost(&String::from_utf8_lossy(&output.stdout)))
        .flatten()
        .filter(|cost| cost.reaches(memory_floor_kib(ram)));
    let calibration = LuksCalibration {
        cipher: cipher.name().to_owned(),
        key_bits: cipher.key_bits(),
        sector_bytes: SECTOR_BYTES,
        argon2,
    };
    result_file::write_result(out_dir, RESULT_FILE, &calibration)
        .with_context(|| format!("writing the result in {}", out_dir.display()))
}

pub(crate) async fn calibrated_cost(out_dir: &Path) -> Result<Option<Argon2Cost>, ResultFileError> {
    let calibration: Option<LuksCalibration> =
        result_file::read_result(out_dir, RESULT_FILE).await?;
    Ok(calibration
        .and_then(|calibration| calibration.argon2)
        .map(Argon2Cost::from))
}

fn memory_floor_kib(ram_bytes: u64) -> u64 {
    if ram_bytes < SMALL_MACHINE_BYTES {
        ram_bytes / 2 / KIB
    } else {
        NORMAL_MEMORY_KIB
    }
}

fn measured_cost(benchmark: &str) -> Option<MeasuredCost> {
    benchmark.lines().find_map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [
            KDF,
            iterations,
            "iterations,",
            memory,
            "memory,",
            parallel,
            "parallel",
            ..,
        ] = words.as_slice()
        else {
            return None;
        };
        Some(MeasuredCost {
            iterations: iterations.parse().ok()?,
            memory_kib: memory.parse().ok()?,
            parallel: parallel.parse().ok()?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BENCHMARK: &str = "# Tests are approximate using memory only (no storage IO).\n\
        argon2id      5 iterations, 1048576 memory, 4 parallel threads (CPUs) for 256-bit key (requested 2000 ms time)\n";

    #[test]
    fn reads_the_argon2id_line_of_the_benchmark() {
        assert_eq!(
            measured_cost(BENCHMARK),
            Some(MeasuredCost {
                iterations: 5,
                memory_kib: 1_048_576,
                parallel: 4,
            })
        );
        assert_eq!(
            measured_cost("PBKDF2-sha256 1234 iterations per second\n"),
            None
        );
    }

    #[test]
    fn a_measurement_below_the_normal_memory_cost_is_not_kept() {
        let busy = MeasuredCost {
            iterations: 4,
            memory_kib: 524_288,
            parallel: 4,
        };
        let eight_gib = 8 * 1024 * 1024 * 1024;
        assert!(!busy.reaches(memory_floor_kib(eight_gib)));
        assert!(busy.reaches(memory_floor_kib(1024 * 1024 * 1024)));
        let full = MeasuredCost {
            memory_kib: 1_048_576,
            ..busy
        };
        assert!(full.reaches(memory_floor_kib(eight_gib)));
        let too_quick = MeasuredCost {
            iterations: 3,
            ..full
        };
        assert!(!too_quick.reaches(memory_floor_kib(eight_gib)));
    }
}
