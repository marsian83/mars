use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use rustix::fd::AsFd;
use rustix::fd::OwnedFd;
use rustix::fs::Mode;
use rustix::fs::OFlags;
use rustix::fs::ResolveFlags;

use super::SystemView;
use super::mount_point;
use crate::runner::Effect;
use crate::runner::MOUNT;
use crate::runner::Runner;
use crate::runner::ToolCall;

const MOUNT_TIMEOUT: Duration = Duration::from_mins(1);
const MAX_FILE_BYTES: u64 = 256 * 1024;
const SWAP_HEADER_BYTES: usize = 4096;
const SWAP_SIGNATURE_AT: usize = 4086;
const HIBERNATION_SIGNATURES: [&[u8]; 4] =
    [b"S1SUSPEND", b"S2SUSPEND", b"ULSUSPEND", b"LINHIB0001"];
const SPEC_PREFIXES: [&str; 6] = ["UUID=", "LABEL=", "PARTUUID=", "PARTLABEL=", "/dev/", "ID="];

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact read from the neighbour, and none implies another"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RootFacts {
    pub(crate) name: Option<String>,
    pub(crate) specs: Vec<String>,
    pub(crate) swap_file_listed: bool,
    pub(crate) swap_file_hibernated: bool,
    pub(crate) swap_file_unreadable: bool,
    pub(crate) left_mounted: bool,
}

impl RootFacts {
    fn joined(mut self, other: Self) -> Self {
        self.specs.extend(other.specs);
        Self {
            name: self.name.or(other.name),
            specs: self.specs,
            swap_file_listed: self.swap_file_listed || other.swap_file_listed,
            swap_file_hibernated: self.swap_file_hibernated || other.swap_file_hibernated,
            swap_file_unreadable: self.swap_file_unreadable || other.swap_file_unreadable,
            left_mounted: self.left_mounted || other.left_mounted,
        }
    }
}

pub(crate) fn mount_options(fs_type: &str) -> Option<&'static str> {
    match fs_type {
        "ext2" | "ext3" | "ext4" => Some("ro,nosuid,nodev,noexec,noload"),
        "btrfs" => Some("ro,nosuid,nodev,noexec,rescue=nologreplay"),
        "xfs" | "f2fs" => Some("ro,nosuid,nodev,noexec,norecovery"),
        _ => None,
    }
}

pub(crate) async fn mount_read_only<R: Runner>(
    runner: &R,
    system: &SystemView,
    work_dir: &Path,
    device: &str,
    fs_type: &str,
) -> Option<PathBuf> {
    let options = mount_options(fs_type)?;
    let leaf = device.trim_start_matches("/dev/").replace('/', "-");
    let target = work_dir.join("neighbour-mount").join(leaf);
    fs::create_dir_all(&target).ok()?;
    mount_point::unmount_if_mounted(runner, system, &target, Effect::Reads)
        .await
        .ok()?;
    let at = target.to_string_lossy().into_owned();
    let call = ToolCall::new(
        MOUNT,
        &["-o", options, "-t", fs_type, device, &at],
        MOUNT_TIMEOUT,
    );
    let output = runner.run(&call).await.ok()?;
    output.succeeded().then_some(target)
}

pub(crate) async fn read_root<R: Runner>(
    runner: &R,
    system: &SystemView,
    work_dir: &Path,
    device: &str,
    fs_type: &str,
) -> Option<RootFacts> {
    let target = mount_read_only(runner, system, work_dir, device, fs_type).await?;
    let reading = target.clone();
    let has_subvolumes = fs_type == "btrfs";
    let facts = tokio::task::spawn_blocking(move || {
        let top = open_folder(rustix::fs::CWD, &reading)?;
        match read_system(&top, &top) {
            None if has_subvolumes => read_subvolumes(&reading, &top),
            system => system,
        }
    })
    .await
    .ok()
    .flatten();
    match mount_point::unmount(runner, &target, Effect::Reads).await {
        Ok(()) => facts,
        Err(_) => Some(RootFacts {
            left_mounted: true,
            ..facts.unwrap_or_default()
        }),
    }
}

fn open_folder(parent: impl AsFd, path: &Path) -> Option<OwnedFd> {
    rustix::fs::openat(
        parent,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()
}

fn read_subvolumes(root: &Path, top: &OwnedFd) -> Option<RootFacts> {
    let mut names: Vec<OsString> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    names.sort_unstable();
    names
        .iter()
        .filter_map(|name| read_system(&open_folder(top, Path::new(name))?, top))
        .reduce(RootFacts::joined)
}

fn read_system(dir: &OwnedFd, top: &OwnedFd) -> Option<RootFacts> {
    let release =
        read_in_root(dir, "etc/os-release").or_else(|| read_in_root(dir, "usr/lib/os-release"))?;
    let release = String::from_utf8_lossy(&release).into_owned();
    let mut facts = RootFacts {
        name: pretty_name(&release),
        ..RootFacts::default()
    };
    let text_of = |path: &str| {
        read_in_root(dir, path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
    };
    let fstab = text_of("etc/fstab");
    facts.specs.extend(fstab_specs(&fstab));
    facts.specs.extend(crypttab_specs(&text_of("etc/crypttab")));
    facts
        .specs
        .extend(cmdline_specs(&text_of("etc/kernel/cmdline")));
    facts
        .specs
        .extend(cmdline_specs(&text_of("etc/default/grub")));
    for file in swap_files(&fstab) {
        let file = Path::new(file);
        facts.swap_file_listed = true;
        match mount_over(&fstab, file) {
            Some(mount) => check_mounted_swap_file(top, &mount, file, &mut facts),
            None => check_swap_file(dir, file, &mut facts),
        }
    }
    Some(facts)
}

fn open_in_root(dir: &OwnedFd, path: &Path, flags: OFlags) -> rustix::io::Result<OwnedFd> {
    rustix::fs::openat2(
        dir,
        path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOCTTY | flags,
        Mode::empty(),
        ResolveFlags::IN_ROOT | ResolveFlags::NO_MAGICLINKS,
    )
}

fn read_in_root(dir: &OwnedFd, path: &str) -> Option<Vec<u8>> {
    let fd = open_in_root(dir, Path::new(path), OFlags::empty()).ok()?;
    let mut bytes = Vec::new();
    File::from(fd)
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

fn check_mounted_swap_file(
    top: &OwnedFd,
    mount: &FstabLine<'_>,
    file: &Path,
    facts: &mut RootFacts,
) {
    let subvolume = mount
        .subvolume
        .and_then(|name| open_in_root(top, Path::new(name), OFlags::DIRECTORY).ok());
    match (subvolume, file.strip_prefix(mount.at)) {
        (Some(subvolume), Ok(file)) => check_swap_file(&subvolume, file, facts),
        _ => facts.swap_file_unreadable = true,
    }
}

fn check_swap_file(dir: &OwnedFd, file: &Path, facts: &mut RootFacts) {
    let fd = match open_in_root(dir, file, OFlags::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return,
        Err(_) => {
            facts.swap_file_unreadable = true;
            return;
        }
    };
    let mut header = vec![0; SWAP_HEADER_BYTES];
    if File::from(fd).read_exact(&mut header).is_err() {
        facts.swap_file_unreadable = true;
        return;
    }
    let tail = &header[SWAP_SIGNATURE_AT..];
    if HIBERNATION_SIGNATURES
        .iter()
        .any(|signature| tail.starts_with(signature))
    {
        facts.swap_file_hibernated = true;
    } else if !tail.starts_with(b"SWAPSPACE2") {
        facts.swap_file_unreadable = true;
    }
}

pub(crate) fn pretty_name(release: &str) -> Option<String> {
    let value_of = |key: &str| {
        release.lines().find_map(|line| {
            let value = line.strip_prefix(key)?.strip_prefix('=')?;
            Some(value.trim().trim_matches(['"', '\'']).to_owned())
        })
    };
    value_of("PRETTY_NAME")
        .or_else(|| value_of("NAME"))
        .filter(|name| !name.is_empty())
}

fn fstab_specs(fstab: &str) -> Vec<String> {
    fstab_lines(fstab)
        .map(|line| line.spec)
        .filter(|spec| SPEC_PREFIXES.iter().any(|prefix| spec.starts_with(prefix)))
        .map(str::to_owned)
        .collect()
}

fn swap_files(fstab: &str) -> Vec<&str> {
    fstab_lines(fstab)
        .filter(|line| line.fs_type == "swap")
        .map(|line| line.spec)
        .filter(|spec| spec.starts_with('/') && !spec.starts_with("/dev/"))
        .collect()
}

struct FstabLine<'a> {
    spec: &'a str,
    at: &'a Path,
    fs_type: &'a str,
    subvolume: Option<&'a str>,
}

fn fstab_lines(fstab: &str) -> impl DoubleEndedIterator<Item = FstabLine<'_>> {
    fstab
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let spec = fields.next()?;
            let at = Path::new(fields.next()?);
            let fs_type = fields.next().unwrap_or_default();
            let mut options = fields.next().unwrap_or_default().split(',');
            let subvolume = options.find_map(|option| option.strip_prefix("subvol="));
            Some(FstabLine {
                spec,
                at,
                fs_type,
                subvolume,
            })
        })
}

fn mount_over<'a>(fstab: &'a str, file: &Path) -> Option<FstabLine<'a>> {
    let root = Path::new("/");
    let mount = fstab_lines(fstab)
        .filter(|mount| file.starts_with(mount.at))
        .max_by_key(|mount| mount.at.components().count())
        .filter(|mount| mount.at != root)?;
    let on_this_filesystem = fstab_lines(fstab)
        .rfind(|other| other.at == root)
        .is_some_and(|other| other.spec == mount.spec);
    Some(FstabLine {
        subvolume: mount.subvolume.filter(|_| on_this_filesystem),
        ..mount
    })
}

fn crypttab_specs(crypttab: &str) -> Vec<String> {
    crypttab
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_whitespace().nth(1))
        .filter(|spec| SPEC_PREFIXES.iter().any(|prefix| spec.starts_with(prefix)))
        .map(str::to_owned)
        .collect()
}

fn cmdline_specs(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .filter_map(|token| {
            let value = ["root=", "resume=", "cryptdevice="]
                .iter()
                .find_map(|key| token.strip_prefix(key))?;
            let device = value.split(':').next().unwrap_or(value);
            SPEC_PREFIXES
                .iter()
                .any(|prefix| device.starts_with(prefix))
                .then(|| device.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_comes_from_os_release() {
        assert_eq!(
            pretty_name("NAME=\"Fedora Linux\"\nPRETTY_NAME=\"Fedora Linux 41\"\n"),
            Some("Fedora Linux 41".to_owned())
        );
    }

    #[test]
    fn specs_are_collected_from_every_file() {
        assert_eq!(
            fstab_specs(
                "# c\nUUID=abc / ext4 defaults 0 1\ntmpfs /tmp tmpfs defaults 0 0\n/dev/sda5 /boot ext4 d 0 2\n"
            ),
            ["UUID=abc", "/dev/sda5"]
        );
        assert_eq!(
            cmdline_specs("quiet root=UUID=1234 resume=/dev/nvme0n1p7 rw"),
            ["UUID=1234", "/dev/nvme0n1p7"]
        );
        assert_eq!(
            swap_files("/swapfile none swap sw 0 0\n/dev/sda3 none swap sw 0 0\n"),
            ["/swapfile"]
        );
    }
}
