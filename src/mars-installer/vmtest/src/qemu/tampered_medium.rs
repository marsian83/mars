use std::fs;
use std::fs::File;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;
use std::process::Command;
use std::process::Stdio;

use anyhow::Context;

use super::images::ImageFormat;
use super::images::create_overlay;
use super::images::run_tool;
use super::live_iso::BOOT_IMAGE;
use super::live_iso::LiveIso;
use super::live_iso::command_line_start;
use crate::host::on_path;

pub(crate) const LAYOUT_TOOL: &str = "xorriso";
const WRITE_TOOL: &str = "qemu-io";
const ISO_BLOCK: u64 = 2048;
const EXTENT_REPORT: &str = "File data lba:";
const EXTENT_FIELDS: usize = 5;
const FLIP: u8 = 0xff;

pub(crate) fn has_tamper_tools() -> bool {
    [LAYOUT_TOOL, WRITE_TOOL].iter().all(|tool| on_path(tool))
}

pub(crate) fn tampered_medium(live: &LiveIso, overlay: &Path) -> anyhow::Result<()> {
    let iso =
        fs::canonicalize(&live.iso).with_context(|| format!("resolving {}", live.iso.display()))?;
    let image = live.iso_file(BOOT_IMAGE)?;
    let inside = command_line_start(&image)?;
    let original = *image
        .get(inside)
        .context("the boot image's command line starts past its end")?;
    let at = boot_image_start(&iso, image.len())? + u64::try_from(inside)?;
    let mut found = [0; 1];
    let mut file = File::open(&iso).with_context(|| format!("opening {}", iso.display()))?;
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut found)?;
    if found[0] != original {
        anyhow::bail!(
            "byte {at} of {} is not the boot image's: its place on the ISO was misread",
            iso.display()
        );
    }
    create_overlay(&iso, ImageFormat::Raw, overlay)?;
    let write = format!("write -P {} {at} 1", original ^ FLIP);
    run_tool(
        Command::new(WRITE_TOOL)
            .args(["-f", "qcow2", "-c", &write])
            .arg(overlay),
    )
}

fn boot_image_start(iso: &Path, size: usize) -> anyhow::Result<u64> {
    let output = Command::new(LAYOUT_TOOL)
        .arg("-indev")
        .arg(iso)
        .args([
            "-find",
            &format!("/{BOOT_IMAGE}"),
            "-exec",
            "report_lba",
            "--",
        ])
        .stderr(Stdio::piped())
        .output()
        .with_context(|| format!("running {LAYOUT_TOOL}"))?;
    if !output.status.success() {
        anyhow::bail!(
            "{LAYOUT_TOOL} couldn't read {}: {}",
            iso.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let report = String::from_utf8_lossy(&output.stdout);
    extent_start(&report, size).with_context(|| {
        format!(
            "{LAYOUT_TOOL} shows no single extent of {size} bytes for /{BOOT_IMAGE}: {}",
            report.trim()
        )
    })
}

fn extent_start(report: &str, size: usize) -> Option<u64> {
    let mut extents = report
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix(EXTENT_REPORT));
    let extent = extents.next()?;
    if extents.next().is_some() {
        return None;
    }
    let fields: Vec<&str> = extent.split(',').map(str::trim).collect();
    if fields.len() != EXTENT_FIELDS || fields.get(3)?.parse::<usize>().ok()? != size {
        return None;
    }
    fields.get(1)?.parse::<u64>().ok()?.checked_mul(ISO_BLOCK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boot_image_starts_at_its_one_extent() {
        let report = "Report layout: xt , Startlba ,   Blocks , Filesize , ISO image path\n\
            File data lba:  0 ,    51956 ,    40807 , 83571736 , '/mars/boot/x86_64/mars-live.efi'\n";
        assert_eq!(extent_start(report, 83_571_736), Some(51_956 * ISO_BLOCK));
        assert_eq!(extent_start(report, 1024), None);
        let split = format!(
            "{report}File data lba:  1 ,    99999 ,        1 ,     1024 , '/mars/boot/x86_64/mars-live.efi'\n"
        );
        assert_eq!(extent_start(&split, 83_571_736), None);
        assert_eq!(extent_start("", 1), None);
    }
}
