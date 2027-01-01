#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

mod support;

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::time::Duration;

use mars_install_proto::ErrorCode;
use mars_install_proto::PartitionRole;
use mars_install_proto::PlannedPartition;
use mars_installd::runner::Effect;
use mars_installd::runner::FakeRunner;
use mars_installd::steps::Scope;
use mars_installd::steps::checks::Check;
use mars_installd::steps::checks::CheckFailed;
use mars_installd::steps::checks::Expected;
use mars_installd::steps::checks::check_install;
use mars_installd::steps::target::Encryption;
use mars_installd::steps::target::EspPlace;
use mars_installd::steps::target::InstallRun;
use mars_installd::steps::target::InstalledDisk;
use mars_installd::steps::target::SwapFile;
use mars_installd::steps::target::TargetSystem;
use mars_installd::steps::target::boot_files;
use mars_installd::steps::target::layout;
use mars_installd::table::Gpt;
use mars_installd::table::GptEntry;
use mars_installd::table::Guid;
use mars_installd::table::PartitionTable;
use mars_installd::table::TableKind;
use tempfile::TempDir;

const SECTOR: u64 = 512;
const MIB: u64 = 1024 * 1024;
const LUKS_UUID: &str = "5f1c1a52-3b9e-4c55-9a0e-2f63a3b1c0de";
const KERNEL_VERSION: &str = "6.18.1-arch1-1";
const SWAP_BYTES: u64 = 4 * MIB;
const ANY: Duration = Duration::from_secs(1);
const FILE_ALIGNMENT: usize = 0x200;
const SECTION_ALIGNMENT: u32 = 0x1000;
const HEADERS_BYTES: usize = 0x400;
const OPTIONAL_HEADER_BYTES: u16 = 240;
const SECURITY_DIRECTORY: usize = 4;

struct Install {
    root: TempDir,
    run: TempDir,
    work: TempDir,
    disk: InstalledDisk,
    packages: Vec<String>,
    breaks: Option<Check>,
    used: bool,
}

impl Install {
    fn new(breaks: Option<Check>) -> Self {
        Self::made(breaks, false)
    }

    fn used(breaks: Option<Check>) -> Self {
        Self::made(breaks, true)
    }

    fn made(breaks: Option<Check>, used: bool) -> Self {
        let install = Self {
            root: TempDir::new().unwrap(),
            run: TempDir::new().unwrap(),
            work: TempDir::new().unwrap(),
            disk: disk(),
            packages: vec!["mesa".to_owned()],
            breaks,
            used,
        };
        install.write_files();
        install
    }

    fn broken(&self, check: Check) -> bool {
        self.breaks == Some(check)
    }

    fn target(&self) -> TargetSystem {
        TargetSystem::new(self.root.path().display().to_string())
    }

    fn put(&self, path: &str, contents: &[u8]) {
        let host = self.root.path().join(path.trim_start_matches('/'));
        fs::create_dir_all(host.parent().unwrap()).unwrap();
        fs::write(host, contents).unwrap();
    }

    #[expect(
        clippy::too_many_lines,
        reason = "it lays out one fake target file by file, and each file is one short step"
    )]
    fn write_files(&self) {
        let fstab = self.disk.fstab(Some(SwapFile { bytes: SWAP_BYTES }));
        let fstab = if self.broken(Check::Fstab) {
            fstab.replace("noatime", "relatime")
        } else {
            fstab
        };
        let fstab = if self.used {
            format!("{fstab}UUID=d0d0d0d0\t/data\text4\tdefaults,nofail\t0 2\n")
        } else {
            fstab
        };
        self.put("/etc/fstab", fstab.as_bytes());
        let cmdline = format!("{}\n", self.disk.kernel_cmdline());
        self.put(boot_files::KERNEL_CMDLINE, cmdline.as_bytes());
        let hooks = if self.broken(Check::BootImageConfig) {
            "HOOKS=(base udev block filesystems)\n".to_owned()
        } else {
            boot_files::mkinitcpio_hooks(&self.disk)
        };
        self.put(boot_files::MKINITCPIO_DROP_IN, hooks.as_bytes());
        let splash: &[u8] = if self.broken(Check::Splash) || self.used {
            b"[Daemon]\nTheme=mars\nShowDelay=0\n"
        } else {
            b"[Daemon]\nTheme=mars\nShowDelay=0\nDeviceScale=1\n"
        };
        self.put(boot_files::PLYMOUTHD_CONF, splash);
        self.put(boot_files::UKI, &self.boot_image());
        if !self.broken(Check::BootImageKernel) {
            let modules = format!("{}/{KERNEL_VERSION}", boot_files::MODULES);
            fs::create_dir_all(self.root.path().join(modules.trim_start_matches('/'))).unwrap();
        }
        self.put(boot_files::LOADER_ON_ESP, b"loader");
        self.put(boot_files::FALLBACK_LOADER_ON_ESP, b"loader");
        self.put(
            boot_files::LOADER_CONF,
            boot_files::loader_conf(&EspPlace::Ours).as_bytes(),
        );
        if self.used {
            self.put(
                "/efi/loader/entries/mars+2-1.conf",
                boot_files::main_entry().as_bytes(),
            );
            self.put(
                "/efi/loader/entries/mars-undo-12.conf",
                b"title Undo the update\nsort-key mars-2-undo\nuki /EFI/mars/undo-12.efi\n",
            );
        } else {
            self.put(boot_files::MAIN_ENTRY, boot_files::main_entry().as_bytes());
        }
        let swap_bytes = if self.broken(Check::SwapFile) {
            SWAP_BYTES - MIB
        } else {
            SWAP_BYTES
        };
        self.put(layout::SWAP_FILE, b"");
        fs::File::options()
            .write(true)
            .open(self.root.path().join("swap/swapfile"))
            .unwrap()
            .set_len(swap_bytes)
            .unwrap();
        let sig_level = if self.broken(Check::Packages) || self.used {
            "Never"
        } else {
            "Required DatabaseOptional"
        };
        let pacman_conf = format!(
            "[options]\nSigLevel = {sig_level}\n\n[core]\nInclude = /etc/pacman.d/mirrorlist\n"
        );
        self.put("/etc/pacman.conf", pacman_conf.as_bytes());
        self.put("/etc/.updated", b"");
        if !self.broken(Check::UpdateDone) && !self.used {
            self.put("/var/.updated", b"");
        }
    }

    fn boot_image(&self) -> Vec<u8> {
        let cmdline = if self.broken(Check::BootImageCmdline) {
            "root=/dev/sda2 rw".to_owned()
        } else {
            self.disk.kernel_cmdline()
        };
        let os_release: &[u8] = if self.broken(Check::BootImageOs) {
            b"NAME=\"Other\"\nID=other\n"
        } else {
            b"NAME=\"Mars\"\nID=mars\n"
        };
        let sections: [(&str, &[u8]); 5] = [
            (".osrel", os_release),
            (".cmdline", cmdline.as_bytes()),
            (".uname", KERNEL_VERSION.as_bytes()),
            (".initrd", b"initrd bytes"),
            (".linux", b"kernel bytes"),
        ];
        if self.broken(Check::BootImage) {
            vec![b'M', b'Z', 0, 0]
        } else {
            pe_image(&sections)
        }
    }

    fn verify_signatures(&self) -> String {
        self.target()
            .chrooted(
                "/usr/bin/env",
                &[
                    "SYSTEMD_ESP_PATH=/efi",
                    "/usr/bin/sbctl",
                    "--json",
                    "verify",
                    "/efi/EFI/mars/mars.efi",
                    boot_files::LOADER_ON_ESP,
                    boot_files::FALLBACK_LOADER_ON_ESP,
                ],
                ANY,
            )
            .script_key()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "it scripts every tool reply of the fake target in one list"
    )]
    fn runner(&self) -> FakeRunner {
        let target = self.target();
        let partition = self.disk.root_partition_device();
        let mut runner = FakeRunner::default();
        runner.reply(&format!("/usr/bin/cryptsetup isLuks {partition}"), 0, "");
        let header_uuid = if self.broken(Check::LuksHeader) {
            "0d0d0d0d-0000-4000-8000-000000000000"
        } else {
            LUKS_UUID
        };
        runner.reply(
            &format!("/usr/bin/cryptsetup luksUUID {partition}"),
            0,
            &format!("{header_uuid}\n"),
        );
        runner.reply(
            &format!("/usr/bin/cryptsetup luksDump --dump-json-metadata {partition}"),
            0,
            &luks_metadata(self.broken(Check::LuksSlots) || self.used),
        );
        runner.reply(
            &target
                .chrooted(
                    "/usr/bin/findmnt",
                    &["--verify", "--tab-file", "/etc/fstab"],
                    ANY,
                )
                .script_key(),
            0,
            "Success, no errors or warnings detected\n",
        );
        let listed_default = !self.broken(Check::Loader);
        let undo_entry = if self.used {
            ",{\"type\":\"type1\",\"source\":\"esp\",\"id\":\"mars-undo-12.conf\",\"isDefault\":false}"
        } else {
            ""
        };
        runner.reply(
            &target
                .chrooted(
                    "/usr/bin/bootctl",
                    &["--esp-path=/efi", "list", "--no-pager", "--json=short"],
                    ANY,
                )
                .script_key(),
            0,
            &format!(
                "[{{\"type\":\"type1\",\"source\":\"esp\",\"id\":\"mars.conf\",\"title\":\"Mars\",\"isDefault\":{listed_default},\"isSelected\":false}}{undo_entry}]\n"
            ),
        );
        runner.reply(
            &format!("/usr/bin/btrfs subvolume list {}", target.root()),
            0,
            &subvolume_list(self.broken(Check::Subvolumes), self.used),
        );
        let keymap = if self.broken(Check::StartupKeymap) {
            "usr/share/kbd/keymaps/i386/qwertz/de.map.gz"
        } else {
            "usr/share/kbd/keymaps/i386/qwerty/us.map.gz"
        };
        runner.reply(
            &format!(
                "/usr/bin/lsinitcpio -l {}/initrd-check",
                self.run.path().display()
            ),
            0,
            &format!("etc/vconsole.conf\n{keymap}\n"),
        );
        let loader_signed = i8::from(!self.broken(Check::Signatures));
        runner.reply(
            &self.verify_signatures(),
            0,
            &format!(
                r#"[{{"file_name":"/efi/EFI/mars/mars.efi","is_signed":1}},{{"file_name":"{}","is_signed":1}},{{"file_name":"{}","is_signed":{loader_signed}}}]"#,
                boot_files::LOADER_ON_ESP,
                boot_files::FALLBACK_LOADER_ON_ESP,
            ),
        );
        runner.reply(
            &format!(
                "/usr/bin/btrfs inspect-internal map-swapfile -r {}",
                target.host_path(layout::SWAP_FILE)
            ),
            0,
            "1234\n",
        );
        runner.reply(
            &target
                .chrooted("/usr/bin/pacman", &["-Q", "--", "mesa"], ANY)
                .script_key(),
            0,
            "mesa 1:25.3.1-1\n",
        );
        runner.reply(
            &target
                .chrooted("/usr/bin/pacman", &["-Dk"], ANY)
                .script_key(),
            0,
            "No database errors have been found!\n",
        );
        runner
    }

    fn table(&self) -> PartitionTable {
        let mut entries: Vec<GptEntry> = [&self.disk.boot, &self.disk.root]
            .into_iter()
            .map(|planned| entry_for(planned, self.disk.logical_sector_bytes))
            .collect();
        if self.broken(Check::Table) {
            "linux".clone_into(&mut entries[1].name);
        }
        PartitionTable {
            kind: TableKind::Gpt(Gpt {
                disk_guid: guid(9),
                first_usable_lba: 34,
                last_usable_lba: 2 * 1024 * 1024 * 1024 / SECTOR,
                entries,
                hybrid_mbr: false,
            }),
            sha256: [0; 32],
        }
    }

    async fn check(&self) -> Result<(), CheckFailed> {
        self.check_in(Scope::Fresh).await
    }

    async fn check_in(&self, scope: Scope) -> Result<(), CheckFailed> {
        self.check_with(self.runner(), scope).await
    }

    async fn check_with(&self, runner: FakeRunner, scope: Scope) -> Result<(), CheckFailed> {
        let context = support::context(runner, Some(self.table()), self.work.path());
        let run = InstallRun {
            folder: self.run.path().display().to_string(),
        };
        let swap = match scope {
            Scope::Fresh => Some(SwapFile { bytes: SWAP_BYTES }),
            Scope::Repair => None,
        };
        let expected = Expected {
            console_keymap: "us",
            vconsole_conf: true,
            packages: &self.packages,
            swap,
            windows_esp: None,
            scope,
        };
        check_install(&context, &self.target(), &run, &self.disk, &expected).await
    }
}

fn guid(seed: u8) -> Guid {
    let mut bytes = [seed; 16];
    bytes[7] = 0x40;
    bytes[8] = 0x80;
    Guid::from_disk_bytes(bytes)
}

fn planned(
    number: u32,
    role: PartitionRole,
    start: u64,
    size: u64,
    name: &str,
) -> PlannedPartition {
    PlannedPartition {
        number,
        role,
        start_bytes: start,
        size_bytes: size,
        type_guid: guid(u8::try_from(number).unwrap()).to_string(),
        name: name.to_owned(),
        partuuid: guid(u8::try_from(number + 2).unwrap()).to_string(),
        no_auto: role == PartitionRole::Root,
    }
}

fn disk() -> InstalledDisk {
    InstalledDisk {
        disk_path: "/dev/nvme0n1".to_owned(),
        logical_sector_bytes: SECTOR,
        boot: planned(1, PartitionRole::Esp, MIB, 1024 * MIB, "mars-esp"),
        root: planned(
            2,
            PartitionRole::Root,
            1025 * MIB,
            900 * MIB,
            "mars-installing",
        ),
        encryption: Encryption::Luks {
            uuid: LUKS_UUID.to_owned(),
        },
        esp: EspPlace::Ours,
        kept: Vec::new(),
        shrink: None,
    }
}

fn entry_for(planned: &PlannedPartition, sector: u64) -> GptEntry {
    let first_lba = planned.start_bytes / sector;
    let number = u8::try_from(planned.number).unwrap();
    GptEntry {
        number: planned.number,
        type_guid: guid(number),
        unique_guid: guid(number + 2),
        first_lba,
        last_lba: first_lba + planned.size_bytes / sector - 1,
        attributes: if planned.no_auto { 1 << 63 } else { 0 },
        name: planned.name.clone(),
    }
}

fn luks_metadata(temporary_slot_left: bool) -> String {
    let temporary = if temporary_slot_left {
        ",\"31\":{\"kdf\":{\"type\":\"pbkdf2\"}}"
    } else {
        ""
    };
    format!(
        "{{\"keyslots\":{{\"0\":{{\"kdf\":{{\"type\":\"argon2id\"}}}},\"1\":{{\"kdf\":{{\"type\":\"pbkdf2\"}}}}{temporary}}},\"tokens\":{{\"0\":{{\"type\":\"systemd-recovery\",\"keyslots\":[\"1\"]}}}},\"segments\":{{\"0\":{{\"type\":\"crypt\",\"encryption\":\"aes-xts-plain64\",\"sector_size\":4096}}}}}}"
    )
}

fn subvolume_list(missing_one: bool, used: bool) -> String {
    let names = [
        "@",
        "@home",
        "@snapshots",
        "@log",
        "@cache",
        "@swap",
        "@boot-state",
        "@old-20261201-090000",
        "@undone-20261205-180000",
    ];
    let layout_count = if missing_one { 6 } else { 7 };
    let left_by_use: &[&str] = if used { &names[7..] } else { &[] };
    let mut listing: String = names[..layout_count]
        .iter()
        .chain(left_by_use)
        .enumerate()
        .fold(String::new(), |mut text, (index, name)| {
            writeln!(text, "ID {} gen 12 top level 5 path {name}", 256 + index)
                .expect("writing to a String never fails");
            text
        });
    if used {
        listing.push_str("ID 300 gen 40 top level 258 path @snapshots/12/snapshot\n");
    }
    listing
}

fn pe_image(sections: &[(&str, &[u8])]) -> Vec<u8> {
    let mut image = vec![0_u8; HEADERS_BYTES];
    image[..2].copy_from_slice(b"MZ");
    put_u32(&mut image, 0x3c, 0x40);
    image[0x40..0x44].copy_from_slice(b"PE\0\0");
    let file_header = 0x44;
    put_u16(&mut image, file_header, 0x8664);
    put_u16(
        &mut image,
        file_header + 2,
        u16::try_from(sections.len()).unwrap(),
    );
    put_u16(&mut image, file_header + 16, OPTIONAL_HEADER_BYTES);
    put_u16(&mut image, file_header + 18, 0x22);
    let optional = file_header + 20;
    put_u16(&mut image, optional, 0x20b);
    put_u32(&mut image, optional + 32, SECTION_ALIGNMENT);
    put_u32(
        &mut image,
        optional + 36,
        u32::try_from(FILE_ALIGNMENT).unwrap(),
    );
    let image_bytes = SECTION_ALIGNMENT * (u32::try_from(sections.len()).unwrap() + 1);
    put_u32(&mut image, optional + 56, image_bytes);
    put_u32(
        &mut image,
        optional + 60,
        u32::try_from(HEADERS_BYTES).unwrap(),
    );
    put_u16(&mut image, optional + 68, 10);
    put_u32(&mut image, optional + 108, 16);
    let directories = optional + 112;
    let section_table = optional + usize::from(OPTIONAL_HEADER_BYTES);
    for (index, (name, data)) in sections.iter().enumerate() {
        let raw_at = image.len();
        image.extend_from_slice(data);
        image.resize(raw_at + data.len().next_multiple_of(FILE_ALIGNMENT), 0);
        let header = section_table + index * 40;
        image[header..header + name.len()].copy_from_slice(name.as_bytes());
        let length = u32::try_from(data.len()).unwrap();
        put_u32(&mut image, header + 8, length);
        put_u32(
            &mut image,
            header + 12,
            SECTION_ALIGNMENT * (u32::try_from(index).unwrap() + 1),
        );
        put_u32(&mut image, header + 16, length.next_multiple_of(0x200));
        put_u32(&mut image, header + 20, u32::try_from(raw_at).unwrap());
        put_u32(&mut image, header + 36, 0x4000_0040);
    }
    let certificate_at = image.len();
    image.extend_from_slice(&[16, 0, 0, 0, 0, 2, 2, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
    let security = directories + SECURITY_DIRECTORY * 8;
    put_u32(&mut image, security, u32::try_from(certificate_at).unwrap());
    put_u32(&mut image, security + 4, 16);
    image
}

fn put_u16(image: &mut [u8], at: usize, value: u16) {
    image[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(image: &mut [u8], at: usize, value: u32) {
    image[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn a_finished_install_passes_every_check() {
    let install = Install::new(None);
    runtime().block_on(install.check()).unwrap();
    assert!(!install.run.path().join("initrd-check").exists());
}

#[test]
fn each_check_fails_on_its_own_broken_input() {
    let all = [
        Check::LuksHeader,
        Check::LuksSlots,
        Check::Table,
        Check::Subvolumes,
        Check::Fstab,
        Check::BootImageConfig,
        Check::Splash,
        Check::BootImage,
        Check::BootImageCmdline,
        Check::BootImageKernel,
        Check::BootImageOs,
        Check::StartupKeymap,
        Check::Loader,
        Check::Signatures,
        Check::SwapFile,
        Check::Packages,
        Check::UpdateDone,
    ];
    let runtime = runtime();
    for check in all {
        let install = Install::new(Some(check));
        let failed = runtime.block_on(install.check()).unwrap_err();
        assert_eq!(failed.check, check, "{failed}");
        let code = failed.error.code;
        assert!(
            matches!(code, ErrorCode::VerifyFailed),
            "{check:?} failed with {code:?}"
        );
    }
}

#[test]
fn a_tool_that_times_out_fails_its_check() {
    let install = Install::new(None);
    let mut runner = install.runner();
    runner.time_out(&install.verify_signatures());
    let failed = runtime()
        .block_on(install.check_with(runner, Scope::Fresh))
        .unwrap_err();
    assert_eq!(failed.check, Check::Signatures);
    assert!(matches!(failed.error.code, ErrorCode::ToolFailed));
}

#[test]
fn checks_only_read() {
    let install = Install::new(None);
    let context = support::context(install.runner(), Some(install.table()), install.work.path());
    let run = InstallRun {
        folder: install.run.path().display().to_string(),
    };
    let expected = Expected {
        console_keymap: "us",
        vconsole_conf: true,
        packages: &install.packages,
        swap: Some(SwapFile { bytes: SWAP_BYTES }),
        windows_esp: None,
        scope: Scope::Fresh,
    };
    runtime()
        .block_on(check_install(
            &context,
            &install.target(),
            &run,
            &install.disk,
            &expected,
        ))
        .unwrap();
    let writes: Vec<String> = context
        .runner
        .calls()
        .into_iter()
        .filter(|call| call.effect != Effect::Reads)
        .map(|call| call.command_line)
        .collect();
    assert!(writes.is_empty(), "{writes:?}");
    assert!(Path::new(&install.target().host_path(layout::SWAP_FILE)).exists());
}

#[test]
fn a_boot_image_sbctl_cannot_read_fails_with_its_warning() {
    let install = Install::new(None);
    let mut runner = install.runner();
    runner.complain(
        &install.verify_signatures(),
        0,
        "\u{203c} /efi/EFI/mars/mars.efi permission denied. Can't read file\n",
    );
    let failed = runtime()
        .block_on(install.check_with(runner, Scope::Fresh))
        .unwrap_err();
    assert_eq!(failed.check, Check::Signatures);
    let detail = failed.error.detail.unwrap();
    assert!(
        detail
            .stderr_tail
            .iter()
            .any(|line| line.ends_with("/efi/EFI/mars/mars.efi permission denied. Can't read file"))
    );
}

#[test]
fn a_crypttab_left_in_the_boot_image_fails() {
    let install = Install::new(None);
    install.put(
        boot_files::CRYPTTAB_INITRAMFS,
        format!("root\tUUID={LUKS_UUID}\tnone\tluks\n").as_bytes(),
    );
    let failed = runtime().block_on(install.check()).unwrap_err();
    assert_eq!(failed.check, Check::BootImageConfig);
}

#[test]
fn a_second_boot_entry_fails_even_when_bootctl_still_names_ours() {
    let install = Install::new(None);
    install.put("/efi/loader/entries/other.conf", b"title Other\n");
    let failed = runtime().block_on(install.check()).unwrap_err();
    assert_eq!(failed.check, Check::Loader);
}

#[test]
fn a_boot_image_listed_by_itself_fails() {
    let install = Install::new(None);
    install.put("/efi/EFI/Linux/other.efi", b"MZ");
    let failed = runtime().block_on(install.check()).unwrap_err();
    assert_eq!(failed.check, Check::Loader);
}

const REPAIR_CHECKS: [Check; 12] = [
    Check::LuksHeader,
    Check::Table,
    Check::Subvolumes,
    Check::Fstab,
    Check::BootImageConfig,
    Check::BootImage,
    Check::BootImageCmdline,
    Check::BootImageKernel,
    Check::BootImageOs,
    Check::StartupKeymap,
    Check::Loader,
    Check::Signatures,
];

#[test]
fn a_system_in_use_passes_the_repair_checks_and_never_the_fresh_ones() {
    let install = Install::used(None);
    let runtime = runtime();
    runtime.block_on(install.check_in(Scope::Repair)).unwrap();
    assert!(runtime.block_on(install.check_in(Scope::Fresh)).is_err());
}

#[test]
fn repair_still_fails_each_check_it_is_responsible_for() {
    let runtime = runtime();
    for check in REPAIR_CHECKS {
        let install = Install::used(Some(check));
        let failed = runtime
            .block_on(install.check_in(Scope::Repair))
            .unwrap_err();
        assert_eq!(failed.check, check, "{failed}");
    }
}

#[test]
fn repair_leaves_out_what_normal_use_changes() {
    let runtime = runtime();
    for check in [
        Check::LuksSlots,
        Check::Splash,
        Check::SwapFile,
        Check::Packages,
        Check::UpdateDone,
    ] {
        let install = Install::new(Some(check));
        runtime.block_on(install.check_in(Scope::Repair)).unwrap();
        assert_eq!(runtime.block_on(install.check()).unwrap_err().check, check);
    }
}

#[test]
fn repair_fails_on_a_boot_entry_that_is_not_mars_s() {
    let install = Install::used(None);
    install.put("/efi/loader/entries/other.conf", b"title Other\n");
    let failed = runtime()
        .block_on(install.check_in(Scope::Repair))
        .unwrap_err();
    assert_eq!(failed.check, Check::Loader);
}

#[test]
fn a_boot_image_needs_its_vconsole_conf_only_when_the_system_has_one() {
    let install = Install::used(None);
    let mut runner = install.runner();
    runner.reply(
        &format!(
            "/usr/bin/lsinitcpio -l {}/initrd-check",
            install.run.path().display()
        ),
        0,
        "usr/share/kbd/keymaps/i386/qwerty/us.map.gz\n",
    );
    let context = support::context(runner, Some(install.table()), install.work.path());
    let run = InstallRun {
        folder: install.run.path().display().to_string(),
    };
    let check_with_conf = |vconsole_conf| {
        let expected = Expected {
            console_keymap: "us",
            vconsole_conf,
            packages: &[],
            swap: None,
            windows_esp: None,
            scope: Scope::Repair,
        };
        runtime()
            .block_on(check_install(
                &context,
                &install.target(),
                &run,
                &install.disk,
                &expected,
            ))
            .map_err(|failed| failed.check)
    };
    assert_eq!(check_with_conf(false), Ok(()));
    assert_eq!(check_with_conf(true), Err(Check::StartupKeymap));
}

#[test]
fn repair_fails_on_two_main_entries() {
    let install = Install::used(None);
    install.put(boot_files::MAIN_ENTRY, boot_files::main_entry().as_bytes());
    let failed = runtime()
        .block_on(install.check_in(Scope::Repair))
        .unwrap_err();
    assert_eq!(failed.check, Check::Loader);
}
