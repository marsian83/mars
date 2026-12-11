use std::path::Path;
use std::process::Command;

use anyhow::Context;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageFormat {
    Raw,
    Qcow2,
}

impl ImageFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Qcow2 => "qcow2",
        }
    }
}

pub(crate) fn create_overlay(
    base: &Path,
    base_format: ImageFormat,
    overlay: &Path,
) -> anyhow::Result<()> {
    let mut command = Command::new("qemu-img");
    command
        .args([
            "create",
            "-q",
            "-f",
            "qcow2",
            "-F",
            base_format.name(),
            "-b",
        ])
        .arg(base)
        .arg(overlay);
    run_tool(&mut command)
}

pub(crate) fn create_image(path: &Path, size: &str) -> anyhow::Result<()> {
    let mut command = Command::new("qemu-img");
    command
        .args(["create", "-q", "-f", "qcow2"])
        .arg(path)
        .arg(size);
    run_tool(&mut command)
}

pub(crate) fn run_tool(command: &mut Command) -> anyhow::Result<()> {
    let output = command
        .output()
        .with_context(|| format!("running {command:?}"))?;
    if !output.status.success() {
        anyhow::bail!(
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}
