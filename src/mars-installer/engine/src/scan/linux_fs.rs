use std::time::Duration;

use mars_install_proto::Refusal;
use sha2::Digest;
use sha2::Sha256;

use super::tool_text::first_number;
use super::tool_text::run_bytes;
use super::tool_text::value_after;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::units;

const DUMPE2FS: &str = "/usr/bin/dumpe2fs";
const BTRFS: &str = "/usr/bin/btrfs";
const RESIZE2FS: &str = "/usr/bin/resize2fs";
const XFS_REPAIR: &str = "/usr/bin/xfs_repair";
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const XFS_TIMEOUT: Duration = Duration::from_secs(600);
const XFS_DIRTY_LOG: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtSuper {
    pub(crate) block_bytes: u64,
    pub(crate) block_count: u64,
    pub(crate) free_blocks: u64,
    pub(crate) clean: bool,
    pub(crate) needs_recovery: bool,
    pub(crate) sha256: String,
}

impl ExtSuper {
    pub(crate) fn fs_bytes(&self) -> u64 {
        self.block_bytes.saturating_mul(self.block_count)
    }

    pub(crate) fn used_bytes(&self) -> u64 {
        self.block_bytes
            .saturating_mul(self.block_count.saturating_sub(self.free_blocks))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BtrfsSuper {
    pub(crate) device_bytes: u64,
    pub(crate) devid: u64,
    pub(crate) num_devices: u64,
    pub(crate) bytes_used: u64,
    pub(crate) log_root: u64,
    pub(crate) fsid: String,
    pub(crate) incompat_flags: u64,
    pub(crate) compat_ro_flags: u64,
    pub(crate) sha256: String,
}

fn cant_tell(device: &str) -> Refusal {
    Refusal::CantTell {
        what: device.to_owned(),
    }
}

fn hash_of(stdout: &[u8]) -> String {
    units::hex(&Sha256::digest(stdout))
}

pub(crate) async fn read_ext_super<R: Runner>(
    runner: &R,
    device: &str,
) -> Result<ExtSuper, Refusal> {
    let call = ToolCall::new(DUMPE2FS, &["-h", device], READ_TIMEOUT);
    let ran = run_bytes(runner, &call)
        .await
        .filter(|ran| ran.exit_code == 0)
        .ok_or_else(|| cant_tell(device))?;
    parse_ext_super(&ran.stdout).ok_or_else(|| cant_tell(device))
}

pub(crate) fn parse_ext_super(stdout: &[u8]) -> Option<ExtSuper> {
    let text = String::from_utf8_lossy(stdout);
    let number = |key| first_number(value_after(&text, key)?);
    let state = value_after(&text, "Filesystem state")?;
    let features = value_after(&text, "Filesystem features")?;
    Some(ExtSuper {
        block_bytes: number("Block size")?,
        block_count: number("Block count")?,
        free_blocks: number("Free blocks")?,
        clean: state == "clean",
        needs_recovery: features.split_whitespace().any(|f| f == "needs_recovery"),
        sha256: hash_of(stdout),
    })
}

pub(crate) async fn read_btrfs_super<R: Runner>(
    runner: &R,
    device: &str,
) -> Result<BtrfsSuper, Refusal> {
    let call = ToolCall::new(
        BTRFS,
        &["inspect-internal", "dump-super", device],
        READ_TIMEOUT,
    );
    let ran = run_bytes(runner, &call)
        .await
        .filter(|ran| ran.exit_code == 0)
        .ok_or_else(|| cant_tell(device))?;
    parse_btrfs_super(&ran.stdout).ok_or_else(|| cant_tell(device))
}

pub(crate) fn parse_btrfs_super(stdout: &[u8]) -> Option<BtrfsSuper> {
    let text = String::from_utf8_lossy(stdout);
    let field = |key: &str| {
        text.lines().find_map(|line| {
            let mut words = line.split_whitespace();
            (words.next()? == key).then(|| words.next().map(str::to_owned))?
        })
    };
    let decimal = |key: &str| field(key)?.parse::<u64>().ok();
    let flags = |key: &str| u64::from_str_radix(field(key)?.strip_prefix("0x")?, 16).ok();
    Some(BtrfsSuper {
        device_bytes: decimal("dev_item.total_bytes")?,
        devid: decimal("dev_item.devid")?,
        num_devices: decimal("num_devices")?,
        bytes_used: decimal("bytes_used")?,
        log_root: decimal("log_root")?,
        fsid: field("fsid")?.to_ascii_lowercase(),
        incompat_flags: flags("incompat_flags")?,
        compat_ro_flags: flags("compat_ro_flags")?,
        sha256: hash_of(stdout),
    })
}

pub(crate) async fn resize2fs_floor<R: Runner>(
    runner: &R,
    device: &str,
    block_bytes: u64,
) -> Option<u64> {
    let call = ToolCall::new(RESIZE2FS, &["-P", device], READ_TIMEOUT);
    let ran = run_bytes(runner, &call).await?;
    if ran.exit_code != 0 {
        return None;
    }
    let text = ran.text();
    let blocks = first_number(value_after(
        &text,
        "Estimated minimum size of the filesystem",
    )?)?;
    blocks.checked_mul(block_bytes)
}

pub(crate) fn estimated_ext_floor(superblock: &ExtSuper) -> u64 {
    let used = superblock.used_bytes();
    used + used / 5 + 512 * units::MIB
}

pub(crate) async fn xfs_log_is_clean<R: Runner>(runner: &R, device: &str) -> Option<bool> {
    let call = ToolCall::new(XFS_REPAIR, &["-n", device], XFS_TIMEOUT);
    let ran = run_bytes(runner, &call).await?;
    match ran.exit_code {
        0 => Some(true),
        XFS_DIRTY_LOG => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ext_superblock_is_read_and_hashed() {
        let text = b"Filesystem state:         clean\nFilesystem features:      has_journal needs_recovery extent\nBlock count:              1000\nFree blocks:              400\nBlock size:               4096\n";
        let parsed = parse_ext_super(text).unwrap_or_else(|| unreachable!());
        assert_eq!(parsed.fs_bytes(), 4_096_000);
        assert!(parsed.clean && parsed.needs_recovery);
        assert_eq!(parsed.used_bytes(), 600 * 4096);
        assert_eq!(parsed.sha256.len(), 64);
    }

    #[test]
    fn a_btrfs_superblock_is_read() {
        let text = b"fsid\t\t\tAAAA-1\nbytes_used\t\t100\nlog_root\t\t0\nnum_devices\t\t1\nincompat_flags\t\t0x361\ncompat_ro_flags\t\t0x0\ndev_item.total_bytes\t5000\ndev_item.devid\t\t1\n";
        let parsed = parse_btrfs_super(text).unwrap_or_else(|| unreachable!());
        assert_eq!(parsed.fsid, "aaaa-1");
        assert_eq!(parsed.device_bytes, 5000);
        assert_eq!(parsed.incompat_flags, 0x361);
        assert_eq!(parsed.devid, 1);
    }
}
