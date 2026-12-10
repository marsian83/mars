use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::DiskEffect;

use super::StepContext;
use super::StepError;
use super::disk_reads;
use super::esp_windows;
use super::failure::erased_and_unfinished;
use super::keys;
use super::luks_dump;
use super::machine_packages;
use super::target::Encryption;
use super::target::EspPlace;
use super::target::InstallRun;
use super::target::InstalledDisk;
use super::target::SwapFile;
use super::target::TargetFiles;
use super::target::TargetSystem;
use super::target::boot_files;
use super::target::bootctl_list;
use super::target::entries;
use super::target::failures;
use super::target::layout;
use super::target::planned_table;
use super::target::sbctl_report;
use super::target::uki;
use super::target_mounts;
use super::tool;
use crate::devices::Devices;
use crate::journal::EspWritten;
use crate::runner::Runner;
use crate::runner::ToolCall;

const BTRFS: &str = "/usr/bin/btrfs";
const BOOTCTL: &str = "/usr/bin/bootctl";
const FINDMNT: &str = "/usr/bin/findmnt";
const SBCTL: &str = "/usr/bin/sbctl";
const LSINITCPIO: &str = "/usr/bin/lsinitcpio";
const QUICK: Duration = Duration::from_secs(60);
const LIST_TIMEOUT: Duration = Duration::from_secs(120);
const MARS_ID: &str = "mars";
const INITRD_COPY: &str = "initrd-check";
const VCONSOLE_IN_IMAGE: &str = "etc/vconsole.conf";
const UPDATE_STAMPS: [&str; 2] = ["/etc/.updated", "/var/.updated"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    LuksHeader,
    LuksSlots,
    Table,
    Subvolumes,
    Fstab,
    BootImageConfig,
    Splash,
    BootImage,
    BootImageCmdline,
    BootImageKernel,
    BootImageOs,
    StartupKeymap,
    Loader,
    WindowsEsp,
    Signatures,
    SwapFile,
    Packages,
    UpdateDone,
}

#[derive(Debug, thiserror::Error)]
#[error("{check:?}: {error}")]
pub struct CheckFailed {
    pub check: Check,
    pub error: StepError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expected<'install> {
    pub console_keymap: &'install str,
    pub packages: &'install [String],
    pub swap: Option<SwapFile>,
    pub windows_esp: Option<&'install EspWritten>,
}

struct Checks<'install, R: Runner, D: Devices> {
    context: &'install StepContext<R, D>,
    files: TargetFiles<'install>,
    run: &'install InstallRun,
    disk: &'install InstalledDisk,
    expected: &'install Expected<'install>,
}

pub async fn check_install<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
    run: &InstallRun,
    disk: &InstalledDisk,
    expected: &Expected<'_>,
) -> Result<(), CheckFailed> {
    let effect = erased_and_unfinished();
    let checks = Checks {
        context,
        files: target.files(&effect),
        run,
        disk,
        expected,
    };
    named(Check::LuksHeader, checks.luks_header()).await?;
    named(Check::LuksSlots, checks.luks_slots()).await?;
    named(Check::Table, checks.table()).await?;
    named(Check::Subvolumes, checks.subvolumes()).await?;
    named(Check::Fstab, checks.fstab()).await?;
    named(Check::BootImageConfig, checks.boot_image_config()).await?;
    named(Check::Splash, checks.splash()).await?;
    checks.boot_image().await?;
    named(Check::Loader, checks.loader()).await?;
    named(Check::WindowsEsp, checks.windows_esp()).await?;
    named(Check::Signatures, checks.signatures()).await?;
    named(Check::SwapFile, checks.swap_file()).await?;
    named(Check::Packages, checks.packages()).await?;
    named(Check::UpdateDone, checks.update_done()).await?;
    Ok(())
}

async fn named(
    check: Check,
    work: impl Future<Output = Result<(), StepError>>,
) -> Result<(), CheckFailed> {
    work.await.map_err(|error| CheckFailed { check, error })
}

impl<R: Runner, D: Devices> Checks<'_, R, D> {
    fn effect(&self) -> &DiskEffect {
        self.files.effect
    }

    fn wrong(&self, what: &str, why: String) -> StepError {
        failures::not_as_planned(what, &why, self.effect())
    }

    async fn run(&self, call: &ToolCall<'_>) -> Result<String, StepError> {
        let output = tool::succeeded(&self.context.runner, call, self.effect()).await?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn luks_uuid(&self) -> Option<&str> {
        match &self.disk.encryption {
            Encryption::Luks { uuid } => Some(uuid),
            Encryption::Off => None,
        }
    }

    async fn luks_header(&self) -> Result<(), StepError> {
        let Some(planned_uuid) = self.luks_uuid() else {
            return Ok(());
        };
        let partition = self.disk.root_partition_device();
        self.run(&ToolCall::new(
            luks_dump::CRYPTSETUP,
            &["isLuks", &partition],
            QUICK,
        ))
        .await?;
        let header_uuid = self
            .run(&ToolCall::new(
                luks_dump::CRYPTSETUP,
                &["luksUUID", &partition],
                QUICK,
            ))
            .await?;
        if header_uuid.trim() == planned_uuid {
            Ok(())
        } else {
            Err(self.wrong(
                "read the LUKS header",
                format!("its UUID is {}, not the planned one", header_uuid.trim()),
            ))
        }
    }

    async fn luks_slots(&self) -> Result<(), StepError> {
        if self.luks_uuid().is_none() {
            return Ok(());
        }
        let partition = self.disk.root_partition_device();
        let header =
            luks_dump::read_header(&self.context.runner, &partition, self.effect()).await?;
        keys::check_final_header(&header)
    }

    async fn table(&self) -> Result<(), StepError> {
        let table =
            disk_reads::table_now(&self.context.disks, &self.disk.disk_path, self.effect()).await?;
        planned_table::table_is_planned(&table, self.disk)
            .map_err(|why| self.wrong("compare the partition table with the plan", why))
    }

    async fn subvolumes(&self) -> Result<(), StepError> {
        let root = Path::new(self.files.system.root());
        target_mounts::check_subvolume_set(self.context, root, self.effect()).await
    }

    async fn fstab(&self) -> Result<(), StepError> {
        let fstab = self.files.read_text("/etc/fstab").await?;
        self.same_text("/etc/fstab", &fstab, &self.disk.fstab(self.expected.swap))?;
        let verify =
            self.files
                .system
                .chrooted(FINDMNT, &["--verify", "--tab-file", "/etc/fstab"], QUICK);
        self.run(&verify).await?;
        Ok(())
    }

    async fn boot_image_config(&self) -> Result<(), StepError> {
        let cmdline = self.files.read_text(boot_files::KERNEL_CMDLINE).await?;
        let planned_cmdline = format!("{}\n", self.disk.kernel_cmdline());
        self.same_text(boot_files::KERNEL_CMDLINE, &cmdline, &planned_cmdline)?;
        let hooks = self.files.read_text(boot_files::MKINITCPIO_DROP_IN).await?;
        self.same_text(
            boot_files::MKINITCPIO_DROP_IN,
            &hooks,
            &boot_files::mkinitcpio_hooks(self.disk),
        )?;
        if self
            .files
            .status(boot_files::CRYPTTAB_INITRAMFS)
            .await?
            .is_some()
        {
            return Err(self.wrong(
                "read crypttab.initramfs",
                "the command line is the only place that opens the disk, yet one is there"
                    .to_owned(),
            ));
        }
        Ok(())
    }

    async fn splash(&self) -> Result<(), StepError> {
        let conf = self.files.read_text(boot_files::PLYMOUTHD_CONF).await?;
        if boot_files::splash_is_sharp(&conf) {
            Ok(())
        } else {
            Err(self.wrong(
                "read plymouthd.conf",
                "it does not choose the mars theme at real pixels".to_owned(),
            ))
        }
    }

    fn same_text(&self, path: &str, found: &str, planned: &str) -> Result<(), StepError> {
        if found == planned {
            Ok(())
        } else {
            Err(self.wrong(
                &format!("read {path}"),
                "it differs from the plan".to_owned(),
            ))
        }
    }

    async fn boot_image(&self) -> Result<(), CheckFailed> {
        let bytes = self
            .files
            .read(&boot_files::uki(&self.disk.esp))
            .await
            .map_err(|error| CheckFailed {
                check: Check::BootImage,
                error,
            })?;
        let fail = |check: Check, why: String| CheckFailed {
            check,
            error: self.wrong("read the boot image", why),
        };
        let parsed =
            uki::read_uki(&bytes).map_err(|fault| fail(Check::BootImage, fault.to_string()))?;
        if !parsed.carries_signature {
            return Err(fail(Check::BootImage, "it carries no signature".to_owned()));
        }
        if parsed.cmdline != self.disk.kernel_cmdline() {
            return Err(fail(
                Check::BootImageCmdline,
                format!("its command line is {:?}", parsed.cmdline),
            ));
        }
        named(
            Check::BootImageKernel,
            self.kernel_present(&parsed.kernel_version),
        )
        .await?;
        if uki::os_release_id(&parsed.os_release) != Some(MARS_ID) {
            return Err(fail(
                Check::BootImageOs,
                "its os-release is not Mars's".to_owned(),
            ));
        }
        if self.luks_uuid().is_some() {
            named(Check::StartupKeymap, self.startup_keymap(parsed.initrd)).await?;
        }
        Ok(())
    }

    async fn kernel_present(&self, version: &str) -> Result<(), StepError> {
        let plain = !version.is_empty() && !version.contains('/') && !version.starts_with('.');
        let folder = format!("{}/{version}", boot_files::MODULES);
        let present = plain
            && self
                .files
                .status(&folder)
                .await?
                .as_ref()
                .is_some_and(entries::is_directory);
        if present {
            Ok(())
        } else {
            Err(self.wrong(
                "find the boot image's kernel",
                format!("{folder} is missing"),
            ))
        }
    }

    async fn startup_keymap(&self, initrd: &[u8]) -> Result<(), StepError> {
        let copy = self.run.path(INITRD_COPY);
        tokio::fs::write(&copy, initrd)
            .await
            .map_err(|error| failures::host_file_failed(&copy, &error, self.effect()))?;
        let listed = self
            .run(&ToolCall::new(LSINITCPIO, &["-l", &copy], LIST_TIMEOUT))
            .await;
        tokio::fs::remove_file(&copy)
            .await
            .map_err(|error| failures::host_file_failed(&copy, &error, self.effect()))?;
        let listed = listed?;
        let keymap_file = format!("{}.map", self.expected.console_keymap);
        let mut has_conf = false;
        let mut has_keymap = false;
        for path in listed
            .lines()
            .map(|line| line.trim().trim_start_matches("./"))
        {
            has_conf |= path == VCONSOLE_IN_IMAGE;
            has_keymap |= path.rsplit('/').next().is_some_and(|name| {
                name == keymap_file || name.starts_with(&format!("{keymap_file}."))
            });
        }
        if has_conf && has_keymap {
            Ok(())
        } else {
            Err(self.wrong(
                "list the boot image",
                format!("it lacks {VCONSOLE_IN_IMAGE} or the {keymap_file} keymap"),
            ))
        }
    }

    async fn loader(&self) -> Result<(), StepError> {
        let esp = &self.disk.esp;
        let loaders = match esp {
            EspPlace::Ours => vec![
                boot_files::LOADER_ON_ESP,
                boot_files::FALLBACK_LOADER_ON_ESP,
            ],
            EspPlace::Windows { .. } => vec![boot_files::LOADER_ON_ESP],
        };
        for loader in loaders {
            if !self.files.is_regular_file(loader).await? {
                return Err(self.wrong("find the boot loader", format!("{loader} is missing")));
            }
        }
        if let EspPlace::Windows { .. } = esp {
            self.loader_is_the_signed_one().await?;
        }
        let loader_conf = self.files.read_text(boot_files::LOADER_CONF).await?;
        self.same_text(
            boot_files::LOADER_CONF,
            &loader_conf,
            boot_files::loader_conf(esp),
        )?;
        let main_entry = boot_files::main_entry_path(esp);
        let entry = self.files.read_text(&main_entry).await?;
        self.same_text(&main_entry, &entry, &boot_files::main_entry())?;
        let entry_files = self
            .files
            .names_in(&boot_files::entries_folder(esp))
            .await?;
        if entry_files != [boot_files::MAIN_ENTRY_ID] {
            return Err(self.wrong("list the boot entries", format!("found {entry_files:?}")));
        }
        self.bootctl_default().await?;
        let auto_listed_images = boot_files::auto_listed_images(esp);
        let auto_listed = match self.files.status(&auto_listed_images).await? {
            Some(_) => self.files.names_in(&auto_listed_images).await?,
            None => Vec::new(),
        };
        if auto_listed.is_empty() {
            Ok(())
        } else {
            Err(self.wrong("list EFI/Linux", format!("it holds {auto_listed:?}")))
        }
    }

    async fn loader_is_the_signed_one(&self) -> Result<(), StepError> {
        let on_esp = self.files.read(boot_files::LOADER_ON_ESP).await?;
        let signed = self.files.read(boot_files::SYSTEMD_BOOT_SIGNED).await?;
        if on_esp == signed {
            Ok(())
        } else {
            Err(self.wrong(
                "compare the loader on Windows' ESP",
                "it is not the signed systemd-boot".to_owned(),
            ))
        }
    }

    async fn bootctl_default(&self) -> Result<(), StepError> {
        let mut args = vec![format!("--esp-path={}", layout::ESP_MOUNT_POINT)];
        if let EspPlace::Windows { .. } = self.disk.esp {
            args.push(format!("--boot-path={}", layout::XBOOTLDR_MOUNT_POINT));
        }
        args.extend(["list", "--no-pager", "--json=short"].map(str::to_owned));
        let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
        let list = self.files.system.chrooted(BOOTCTL, &borrowed, QUICK);
        let listed = self.run(&list).await?;
        match bootctl_list::only_default_entry(&listed) {
            Ok(id) if id == boot_files::MAIN_ENTRY_ID => Ok(()),
            Ok(id) => Err(self.wrong("ask bootctl", format!("its default is {id}"))),
            Err(why) => Err(self.wrong("ask bootctl", why)),
        }
    }

    async fn windows_esp(&self) -> Result<(), StepError> {
        let EspPlace::Windows { .. } = self.disk.esp else {
            return Ok(());
        };
        let Some(written) = self.expected.windows_esp else {
            return Err(self.wrong(
                "compare Windows' ESP",
                "the install kept no picture of it".to_owned(),
            ));
        };
        let root = PathBuf::from(self.files.system.host_path(layout::ESP_MOUNT_POINT));
        let now = tokio::task::spawn_blocking(move || esp_windows::picture_of(&root))
            .await
            .map_err(|error| self.wrong("read Windows' ESP", error.to_string()))?
            .map_err(|error| self.wrong("read Windows' ESP", error.to_string()))?;
        if now == esp_windows::with_ours_added(&written.before, &written.files) {
            Ok(())
        } else {
            Err(self.wrong(
                "compare Windows' ESP",
                "it holds more, less or other than its own files and our two".to_owned(),
            ))
        }
    }

    async fn signatures(&self) -> Result<(), StepError> {
        let report = self
            .run(&self.files.system.chrooted(SBCTL, &["verify"], QUICK))
            .await?;
        let signed = sbctl_report::signed_files(&report, &self.windows_own_files())
            .map_err(|line| self.wrong("verify the signatures", line))?;
        let uki = boot_files::uki(&self.disk.esp);
        let required = match self.disk.esp {
            EspPlace::Ours => vec![
                uki.as_str(),
                boot_files::LOADER_ON_ESP,
                boot_files::FALLBACK_LOADER_ON_ESP,
            ],
            EspPlace::Windows { .. } => vec![uki.as_str(), boot_files::SYSTEMD_BOOT_SIGNED],
        };
        match required.iter().find(|path| !signed.contains(**path)) {
            Some(unsigned) => Err(self.wrong(
                "verify the signatures",
                format!("{unsigned} is not shown as signed"),
            )),
            None => Ok(()),
        }
    }

    fn windows_own_files(&self) -> BTreeSet<String> {
        let Some(written) = self.expected.windows_esp else {
            return BTreeSet::new();
        };
        written
            .before
            .keys()
            .map(|relative| format!("{}/{relative}", layout::ESP_MOUNT_POINT))
            .collect()
    }

    async fn swap_file(&self) -> Result<(), StepError> {
        let status = self.files.status(layout::SWAP_FILE).await?;
        let Some(swap) = self.expected.swap else {
            return match status {
                None => Ok(()),
                Some(_) => Err(self.wrong("find the swap file", "none was planned".to_owned())),
            };
        };
        let sized = status.is_some_and(|stat| {
            entries::is_regular_file(&stat) && u64::try_from(stat.st_size).ok() == Some(swap.bytes)
        });
        if !sized {
            return Err(self.wrong(
                "find the swap file",
                "missing or not the planned size".to_owned(),
            ));
        }
        let host_path = self.files.system.host_path(layout::SWAP_FILE);
        let map = ToolCall::new(
            BTRFS,
            &["inspect-internal", "map-swapfile", "-r", &host_path],
            QUICK,
        );
        self.run(&map).await?;
        Ok(())
    }

    async fn packages(&self) -> Result<(), StepError> {
        machine_packages::check_packages(
            &self.context.runner,
            self.files.system,
            self.expected.packages,
            self.effect(),
        )
        .await?;
        machine_packages::check_signatures_required(self.files.system, self.effect()).await
    }

    async fn update_done(&self) -> Result<(), StepError> {
        for stamp in UPDATE_STAMPS {
            if !self.files.is_regular_file(stamp).await? {
                return Err(self.wrong("find the update stamps", format!("{stamp} is missing")));
            }
        }
        Ok(())
    }
}
