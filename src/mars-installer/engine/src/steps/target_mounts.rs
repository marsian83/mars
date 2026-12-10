use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::Scope;
use super::StepContext;
use super::StepError;
use super::tool;
use crate::devices::Devices;
use crate::runner::BTRFS;
use crate::runner::MOUNT;
use crate::runner::Runner;
use crate::runner::ToolCall;

const MOUNT_TIMEOUT: Duration = Duration::from_secs(30);
const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const TOP_LEVEL_DIR: &str = "top-level";
const TOP_LEVEL_ID: &str = "5";
pub const MOUNT_OPTIONS: &str = "noatime,compress=zstd:1";

pub const SUBVOLUMES: [Subvolume; 7] = [
    Subvolume::new("@", ""),
    Subvolume::new("@home", "home"),
    Subvolume::new("@snapshots", ".snapshots"),
    Subvolume::new("@log", "var/log"),
    Subvolume::new("@cache", "var/cache"),
    Subvolume::new("@swap", "swap"),
    Subvolume::new("@boot-state", "var/lib/mars-boot"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subvolume {
    pub name: &'static str,
    pub mount_point: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubvolumeListFault {
    #[error("a line btrfs subvolume list doesn't print: {0}")]
    Unreadable(String),
    #[error("the top level holds {found:?}, not the layout's subvolumes")]
    NotTheLayout { found: Vec<String> },
}

impl Subvolume {
    const fn new(name: &'static str, mount_point: &'static str) -> Self {
        Self { name, mount_point }
    }
}

pub async fn mount_top_level<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
    effect_if_not: &DiskEffect,
) -> Result<PathBuf, StepError> {
    let top_level = ctx.work_dir.join(TOP_LEVEL_DIR);
    make_dir(&top_level, effect_if_not)?;
    let options = format!("subvolid={TOP_LEVEL_ID},{MOUNT_OPTIONS}");
    let mount_point = top_level.display().to_string();
    let mount = ToolCall::write(
        MOUNT,
        &[
            "--types",
            "btrfs",
            "--options",
            &options,
            device,
            &mount_point,
        ],
        MOUNT_TIMEOUT,
    );
    tool::succeeded(&ctx.runner, &mount, effect_if_not).await?;
    Ok(top_level)
}

pub async fn check_subvolume_set<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    top_level: &Path,
    scope: Scope,
    effect_if_not: &DiskEffect,
) -> Result<(), StepError> {
    let path = top_level.display().to_string();
    let list = ToolCall::new(BTRFS, &["subvolume", "list", &path], LIST_TIMEOUT);
    let output = tool::succeeded(&ctx.runner, &list, effect_if_not).await?;
    let listing = String::from_utf8_lossy(&output.stdout);
    let checked = match scope {
        Scope::Fresh => layout_subvolumes_only(&listing),
        Scope::Repair => layout_subvolumes_present(&listing),
    };
    checked.map_err(|fault| {
        StepError::new(ErrorCode::VerifyFailed, effect_if_not.clone()).with_line(fault.to_string())
    })
}

pub fn layout_subvolumes_only(listing: &str) -> Result<(), SubvolumeListFault> {
    let found = top_level_subvolumes(listing)?;
    if found == layout_names() {
        Ok(())
    } else {
        Err(SubvolumeListFault::NotTheLayout {
            found: found.into_iter().collect(),
        })
    }
}

pub fn layout_subvolumes_present(listing: &str) -> Result<(), SubvolumeListFault> {
    let found = top_level_subvolumes(listing)?;
    if layout_names().is_subset(&found) {
        Ok(())
    } else {
        Err(SubvolumeListFault::NotTheLayout {
            found: found.into_iter().collect(),
        })
    }
}

fn layout_names() -> BTreeSet<String> {
    SUBVOLUMES
        .iter()
        .map(|subvolume| subvolume.name.to_owned())
        .collect()
}

fn top_level_subvolumes(listing: &str) -> Result<BTreeSet<String>, SubvolumeListFault> {
    let mut found = BTreeSet::new();
    for line in listing.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [
            "ID",
            id,
            "gen",
            generation,
            "top",
            "level",
            parent,
            "path",
            path,
        ] = fields.as_slice()
        else {
            return Err(SubvolumeListFault::Unreadable(line.to_owned()));
        };
        let numbers_read = [id, generation, parent]
            .iter()
            .all(|number| number.parse::<u64>().is_ok());
        if !numbers_read {
            return Err(SubvolumeListFault::Unreadable(line.to_owned()));
        }
        if *parent == TOP_LEVEL_ID {
            found.insert((*path).to_owned());
        }
    }
    Ok(found)
}

fn make_dir(path: &Path, effect_if_not: &DiskEffect) -> Result<(), StepError> {
    fs::create_dir_all(path).map_err(|error| {
        StepError::new(ErrorCode::ToolFailed, effect_if_not.clone())
            .because(FailureReason::FolderNotMade)
            .with_line(format!("{}: {error}", path.display()))
    })
}
