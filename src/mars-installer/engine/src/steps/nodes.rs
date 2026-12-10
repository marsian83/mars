use std::fs;
use std::io;
use std::path::Path;

use crate::scan::SystemView;

const BY_PARTUUID: &str = "dev/disk/by-partuuid";
const MAPPER: &str = "dev/mapper";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionNode {
    pub kernel_name: String,
    pub disk_kernel_name: String,
    pub number: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapperNode {
    pub kernel_name: String,
    pub dm_uuid: String,
    pub slaves: Vec<String>,
}

#[must_use]
pub fn partuuid_path(partuuid: &str) -> String {
    format!("/{BY_PARTUUID}/{partuuid}")
}

#[must_use]
pub fn mapper_path(name: &str) -> String {
    format!("/{MAPPER}/{name}")
}

pub fn partition_by_partuuid(system: &SystemView, partuuid: &str) -> io::Result<PartitionNode> {
    let kernel_name = kernel_name_behind(system, &system.root.join(BY_PARTUUID).join(partuuid))?;
    let in_sysfs = fs::canonicalize(system.sys.join("class/block").join(&kernel_name))?;
    let disk_in_sysfs = in_sysfs
        .parent()
        .ok_or_else(|| io::Error::other(format!("{} has no disk", in_sysfs.display())))?;
    let disk_kernel_name = file_name_of(disk_in_sysfs)?;
    let number = fs::read_to_string(in_sysfs.join("partition"))?
        .trim()
        .parse()
        .map_err(io::Error::other)?;
    Ok(PartitionNode {
        kernel_name,
        disk_kernel_name,
        number,
    })
}

pub fn mapper_by_name(system: &SystemView, name: &str) -> io::Result<Option<MapperNode>> {
    let link = system.root.join(MAPPER).join(name);
    match fs::symlink_metadata(&link) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let kernel_name = kernel_name_behind(system, &link)?;
    let block = system.sys.join("block").join(&kernel_name);
    let dm_uuid = fs::read_to_string(block.join("dm/uuid"))?.trim().to_owned();
    let mut slaves = Vec::new();
    for entry in fs::read_dir(block.join("slaves"))? {
        slaves.push(entry?.file_name().to_string_lossy().into_owned());
    }
    slaves.sort();
    Ok(Some(MapperNode {
        kernel_name,
        dm_uuid,
        slaves,
    }))
}

#[must_use]
pub fn is_rotational(system: &SystemView, disk_kernel_name: &str) -> Option<bool> {
    let path = system
        .sys
        .join("block")
        .join(disk_kernel_name)
        .join("queue/rotational");
    match fs::read_to_string(path).ok()?.trim() {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

fn kernel_name_behind(system: &SystemView, link: &Path) -> io::Result<String> {
    let device = fs::canonicalize(link)?;
    let inside_dev = device
        .strip_prefix(system.root.join("dev"))
        .map_err(|_| io::Error::other(format!("{} is not a device node", link.display())))?;
    file_name_of(inside_dev)
}

fn file_name_of(path: &Path) -> io::Result<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| io::Error::other(format!("{} has no name", path.display())))
}
