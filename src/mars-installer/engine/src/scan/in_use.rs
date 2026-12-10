use std::collections::HashMap;
use std::collections::HashSet;

use mars_install_proto::Refusal;

use super::DeviceNumber;
use super::ScanError;
use super::SystemView;
use super::lsblk::BlockNode;

const SWAP_MOUNTPOINT: &str = "[SWAP]";

#[derive(Debug, PartialEq, Eq)]
struct Mount {
    device_number: Option<DeviceNumber>,
    source: String,
    at: String,
}

pub(super) struct InUse {
    mounts: Vec<Mount>,
    swap_paths: HashSet<String>,
    loop_backing: HashMap<String, String>,
}

impl InUse {
    pub(super) fn read(system: &SystemView) -> Result<Self, ScanError> {
        Ok(Self {
            mounts: mounts(&system.read_proc("self/mountinfo")?),
            swap_paths: swap_paths(&system.read_proc("swaps")?),
            loop_backing: system.loop_backing_files()?,
        })
    }

    pub(super) fn is_mounted_at(&self, node: &BlockNode, mount_point: &str) -> bool {
        self.mounts_of(node).any(|mount| mount.at == mount_point)
    }

    pub(super) fn refusal_for(
        &self,
        device: &BlockNode,
        holders: &[&BlockNode],
    ) -> Option<Refusal> {
        let named = device.path.clone();
        let held_below = holders
            .iter()
            .flat_map(|holder| std::iter::once(*holder).chain(holder.descendants()));
        for node in std::iter::once(device).chain(held_below) {
            if let Some(at) = self.mount_point_of(node) {
                return Some(Refusal::Mounted { device: named, at });
            }
            if self.is_swap(node) {
                return Some(Refusal::SwapOn { device: named });
            }
            let backing = [node.path.clone(), node.kernel_path()];
            if let Some(loop_device) = backing.iter().find_map(|path| self.loop_backing.get(path)) {
                return Some(Refusal::Held {
                    device: named,
                    holder: loop_device.clone(),
                });
            }
        }
        holders.first().map(|holder| Refusal::Held {
            device: named,
            holder: holder.name.clone(),
        })
    }

    fn mounts_of<'mounts>(&'mounts self, node: &BlockNode) -> impl Iterator<Item = &'mounts Mount> {
        let kernel_path = node.kernel_path();
        let path = node.path.clone();
        let device_number = node.device_number;
        self.mounts.iter().filter(move |mount| {
            mount.device_number == Some(device_number)
                || mount.source == path
                || mount.source == kernel_path
        })
    }

    fn mount_point_of(&self, node: &BlockNode) -> Option<String> {
        let listed = node
            .mountpoints
            .iter()
            .flatten()
            .find(|at| *at != SWAP_MOUNTPOINT);
        listed
            .cloned()
            .or_else(|| self.mounts_of(node).next().map(|mount| mount.at.clone()))
    }

    fn is_swap(&self, node: &BlockNode) -> bool {
        node.mountpoints
            .iter()
            .flatten()
            .any(|at| at == SWAP_MOUNTPOINT)
            || self.swap_paths.contains(&node.path)
            || self.swap_paths.contains(&node.kernel_path())
    }
}

fn mounts(mountinfo: &str) -> Vec<Mount> {
    mountinfo.lines().filter_map(mount_from_line).collect()
}

fn mount_from_line(line: &str) -> Option<Mount> {
    let (before, after) = line.split_once(" - ")?;
    let mut fields = before.split(' ');
    let device_number = fields.nth(2)?.parse().ok();
    let at = fields.nth(1)?.to_owned();
    let source = after.split(' ').nth(1)?.to_owned();
    Some(Mount {
        device_number,
        source,
        at,
    })
}

fn swap_paths(swaps: &str) -> HashSet<String> {
    swaps
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountinfo_gives_device_source_and_place() {
        let line = "36 1 0:42 / /home rw,noatime shared:1 - btrfs /dev/nvme0n1p2 rw,subvol=/@home";
        assert_eq!(
            mount_from_line(line),
            Some(Mount {
                device_number: Some(DeviceNumber {
                    major: 0,
                    minor: 42
                }),
                source: "/dev/nvme0n1p2".to_owned(),
                at: "/home".to_owned(),
            })
        );
    }

    #[test]
    fn swaps_skip_their_header() {
        let swaps = "Filename\tType\tSize\tUsed\tPriority\n/dev/sdb3 partition 4194300 0 -2\n";
        assert_eq!(swap_paths(swaps), HashSet::from(["/dev/sdb3".to_owned()]));
    }
}
