use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;

use serde_json::json;

use super::firmware;
use super::live_iso::LiveIso;
use crate::matrix::Bus;
use crate::matrix::DiskSpec;
use crate::matrix::FirmwareKind;
use crate::matrix::Graphics;
use crate::matrix::MachineOptions;
use crate::matrix::Medium;

pub(crate) const AGENT_PORT: &str = "org.mars.vmtest.agent";
pub(crate) const ENGINE_PORT: &str = "org.mars.install.test";
pub(crate) const AGENT_SOCKET: &str = "agent.sock";
pub(crate) const ENGINE_SOCKET: &str = "engine.sock";
pub(crate) const QMP_SOCKET: &str = "qmp.sock";
pub(crate) const TPM_SOCKET: &str = "swtpm.sock";
const FIRST_DISK_SLOT: usize = 0x10;
const CHANNELS_SLOT: &str = "0x08";
const XHCI_SLOT: &str = "0x09";
const MEDIUM_USB_PORT: usize = 1;
const FIRST_DISK_USB_PORT: usize = 2;
const MEDIUM_CDROM_BUS: &str = "ide.5";

pub(crate) struct AttachedDisk<'spec> {
    pub(crate) spec: &'spec DiskSpec,
    pub(crate) image: PathBuf,
}

pub(crate) enum BootFrom<'boot> {
    Live {
        iso: &'boot LiveIso,
    },
    Firmware {
        iso: &'boot LiveIso,
        medium_image: Option<&'boot Path>,
        credentials: &'boot [PathBuf],
    },
    Disks {
        credentials: &'boot [PathBuf],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediumBoot {
    ByKernel,
    ByFirmware,
}

pub(crate) struct MachineSpec<'spec> {
    pub(crate) logs: &'spec Path,
    pub(crate) firmware: FirmwareKind,
    pub(crate) vars: &'spec Path,
    pub(crate) disks: &'spec [AttachedDisk<'spec>],
    pub(crate) boot: BootFrom<'spec>,
    pub(crate) options: &'spec MachineOptions,
}

pub(crate) struct ArgList(Vec<OsString>);

impl ArgList {
    fn flag(&mut self, flag: &str, value: impl AsRef<OsStr>) {
        self.0.push(flag.into());
        self.0.push(value.as_ref().to_owned());
    }

    fn path_option(&mut self, flag: &str, before: &str, path: &Path, after: &str) {
        let mut value = OsString::from(before);
        value.push(path);
        value.push(after);
        self.flag(flag, value);
    }

    pub(crate) fn into_vec(self) -> Vec<OsString> {
        self.0
    }
}

pub(crate) fn qemu_args(spec: &MachineSpec<'_>, sockets: &Path) -> ArgList {
    let mut args = ArgList(Vec::new());
    base_args(&mut args, spec);
    firmware_args(&mut args, spec);
    display_args(&mut args, spec.options.graphics);
    args.path_option(
        "-chardev",
        "file,id=serial0,path=",
        &spec.logs.join("serial.log"),
        "",
    );
    args.flag("-serial", "chardev:serial0");
    args.path_option(
        "-qmp",
        "unix:",
        &sockets.join(QMP_SOCKET),
        ",server=on,wait=off",
    );
    args.flag("-device", format!("qemu-xhci,id=xhci,addr={XHCI_SLOT}"));
    for (index, disk) in spec.disks.iter().enumerate() {
        disk_args(&mut args, index, disk);
    }
    match &spec.boot {
        BootFrom::Live { iso } => {
            medium_args(
                &mut args,
                &iso.iso,
                None,
                spec.options.medium,
                MediumBoot::ByKernel,
            );
            kernel_args(&mut args, iso, spec.options);
            channel_args(&mut args, sockets);
        }
        BootFrom::Firmware {
            iso,
            medium_image,
            credentials,
        } => {
            medium_args(
                &mut args,
                &iso.iso,
                *medium_image,
                spec.options.medium,
                MediumBoot::ByFirmware,
            );
            credential_args(&mut args, credentials);
        }
        BootFrom::Disks { credentials } => credential_args(&mut args, credentials),
    }
    if spec.options.tpm {
        args.path_option(
            "-chardev",
            "socket,id=tpm,path=",
            &sockets.join(TPM_SOCKET),
            "",
        );
        args.flag("-tpmdev", "emulator,id=tpm0,chardev=tpm");
        args.flag("-device", "tpm-crb,tpmdev=tpm0");
    }
    args
}

fn base_args(args: &mut ArgList, spec: &MachineSpec<'_>) {
    args.0
        .extend(["-nodefaults", "-no-user-config"].map(OsString::from));
    args.flag("-machine", "q35,smm=on,accel=kvm");
    args.flag("-cpu", &spec.options.cpu);
    args.flag("-smp", spec.options.cpus.to_string());
    args.flag("-m", spec.options.memory_mib.to_string());
}

fn firmware_args(args: &mut ArgList, spec: &MachineSpec<'_>) {
    if firmware::has_secure_boot(spec.firmware) {
        args.flag("-global", "driver=cfi.pflash01,property=secure,value=on");
    }
    let code = firmware::code(spec.firmware);
    args.path_option(
        "-drive",
        "if=pflash,format=raw,unit=0,readonly=on,file=",
        &code,
        "",
    );
    args.path_option("-drive", "if=pflash,format=raw,unit=1,file=", spec.vars, "");
}

fn display_args(args: &mut ArgList, graphics: Graphics) {
    let device = match graphics {
        Graphics::Std => "VGA",
        Graphics::Virtio => "virtio-vga",
        Graphics::VirtioGl => "virtio-vga-gl",
        Graphics::Qxl => "qxl-vga",
        Graphics::Vmware => "vmware-svga",
    };
    args.flag("-device", device);
    let display = match graphics {
        Graphics::VirtioGl => "egl-headless",
        Graphics::Std | Graphics::Virtio | Graphics::Qxl | Graphics::Vmware => "none",
    };
    args.flag("-display", display);
}

fn disk_args(args: &mut ArgList, index: usize, disk: &AttachedDisk<'_>) {
    let node = format!("disk-{}", disk.spec.name);
    let blockdev = json!({
        "driver": "qcow2",
        "node-name": node,
        "file": {"driver": "file", "filename": disk.image},
    });
    args.flag("-blockdev", blockdev.to_string());
    let serial = disk.spec.serial();
    let sectors = format!(
        "logical_block_size={},physical_block_size={}",
        disk.spec.logical_sector, disk.spec.physical_sector
    );
    let slot = FIRST_DISK_SLOT + index;
    let device = match disk.spec.bus {
        Bus::Virtio => {
            format!("virtio-blk-pci,drive={node},serial={serial},addr={slot:#x},{sectors}")
        }
        Bus::Nvme => format!("nvme,drive={node},serial={serial},addr={slot:#x},{sectors}"),
        Bus::Sata => format!("ide-hd,drive={node},serial={serial},bus=ide.{index}"),
        Bus::Usb => format!(
            "usb-storage,drive={node},serial={serial},bus=xhci.0,port={},removable=off",
            FIRST_DISK_USB_PORT + index
        ),
    };
    args.flag("-device", device);
}

fn credential_args(args: &mut ArgList, credentials: &[PathBuf]) {
    for credential in credentials {
        args.path_option("-smbios", "type=11,path=", credential, "");
    }
}

fn medium_args(
    args: &mut ArgList,
    iso: &Path,
    medium_image: Option<&Path>,
    medium: Medium,
    boot: MediumBoot,
) {
    let (driver, image) = match medium_image {
        Some(medium_image) => ("qcow2", medium_image),
        None => ("raw", iso),
    };
    let blockdev = json!({
        "driver": driver,
        "node-name": "medium",
        "read-only": true,
        "file": {"driver": "file", "filename": image, "read-only": true},
    });
    args.flag("-blockdev", blockdev.to_string());
    let mut device = match medium {
        Medium::Usb => {
            format!("usb-storage,drive=medium,bus=xhci.0,port={MEDIUM_USB_PORT},removable=on")
        }
        Medium::Cdrom => format!("ide-cd,drive=medium,bus={MEDIUM_CDROM_BUS}"),
    };
    if boot == MediumBoot::ByFirmware {
        device.push_str(",bootindex=0");
    }
    args.flag("-device", device);
}

fn kernel_args(args: &mut ArgList, iso: &LiveIso, options: &MachineOptions) {
    args.flag("-kernel", &iso.kernel);
    args.flag("-initrd", &iso.initrd);
    let words: Vec<&str> = iso
        .words
        .iter()
        .chain(&options.kernel_words)
        .map(String::as_str)
        .collect();
    args.flag("-append", words.join(" "));
}

fn channel_args(args: &mut ArgList, sockets: &Path) {
    args.flag(
        "-device",
        format!("virtio-serial-pci,id=channels,addr={CHANNELS_SLOT}"),
    );
    for (id, socket, port) in [
        ("agent", AGENT_SOCKET, AGENT_PORT),
        ("engine", ENGINE_SOCKET, ENGINE_PORT),
    ] {
        let before = format!("socket,id={id},path=");
        args.path_option(
            "-chardev",
            &before,
            &sockets.join(socket),
            ",server=on,wait=off",
        );
        args.flag(
            "-device",
            format!("virtserialport,bus=channels.0,chardev={id},name={port}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matrix::FixtureSpec;

    fn fixture() -> FixtureSpec {
        toml::from_str(
            r#"disks = [{ name = "a", size = "64G" }, { name = "b", size = "8G", bus = "nvme", logical_sector = 4096, physical_sector = 4096 }]"#,
        )
        .unwrap()
    }

    fn text(args: ArgList) -> String {
        args.into_vec()
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn disks_keep_their_slot_and_serial_from_boot_to_boot() {
        let fixture = fixture();
        let disks: Vec<AttachedDisk<'_>> = fixture
            .disks
            .iter()
            .map(|spec| AttachedDisk {
                spec,
                image: PathBuf::from(format!("/images/{}.qcow2", spec.name)),
            })
            .collect();
        let options = MachineOptions::default();
        let spec = MachineSpec {
            logs: Path::new("/logs"),
            firmware: FirmwareKind::Plain,
            vars: Path::new("/logs/vars.fd"),
            disks: &disks,
            boot: BootFrom::Disks { credentials: &[] },
            options: &options,
        };
        let line = text(qemu_args(&spec, Path::new("/run/s")));
        assert!(line.contains("virtio-blk-pci,drive=disk-a,serial=vmtest-a,addr=0x10"));
        assert!(
            line.contains("nvme,drive=disk-b,serial=vmtest-b,addr=0x11,logical_block_size=4096")
        );
        assert!(!line.contains("secure,value=on"));
        assert!(!line.contains("-kernel"));
    }

    fn firmware_line(live: &LiveIso, medium_image: Option<&Path>) -> String {
        let options = MachineOptions::default();
        let spec = MachineSpec {
            logs: Path::new("/logs"),
            firmware: FirmwareKind::Plain,
            vars: Path::new("/logs/vars.fd"),
            disks: &[],
            boot: BootFrom::Firmware {
                iso: live,
                medium_image,
                credentials: &[],
            },
            options: &options,
        };
        text(qemu_args(&spec, Path::new("/run/s")))
    }

    #[test]
    fn a_firmware_boot_starts_the_iso_or_a_medium_image_made_for_the_run() {
        let live = LiveIso {
            iso: PathBuf::from("/out/mars.iso"),
            kernel: PathBuf::from("/cache/kernel"),
            initrd: PathBuf::from("/cache/initrd"),
            words: Vec::new(),
        };
        let plain = firmware_line(&live, None);
        assert!(plain.contains(r#""driver":"raw""#));
        assert!(plain.contains("/out/mars.iso"));
        assert!(
            plain.contains("usb-storage,drive=medium,bus=xhci.0,port=1,removable=on,bootindex=0")
        );
        assert!(!plain.contains("-kernel"));
        let tampered = firmware_line(&live, Some(Path::new("/logs/medium.qcow2")));
        assert!(tampered.contains(r#""driver":"qcow2""#));
        assert!(tampered.contains("/logs/medium.qcow2"));
        assert!(!tampered.contains("/out/mars.iso"));
    }
}
