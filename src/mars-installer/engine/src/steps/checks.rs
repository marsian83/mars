use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

pub use mars_install_proto::Check;
use mars_install_proto::DiskEffect;

use super::Scope;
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
use crate::runner::BTRFS;
use crate::runner::CRYPTSETUP;
use crate::runner::ENV;
use crate::runner::FINDMNT;
use crate::runner::LSINITCPIO;
use crate::runner::Runner;
use crate::runner::SBCTL;
use crate::runner::ToolCall;
use crate::runner::ToolOutput;

mod loader;

const QUICK: Duration = Duration::from_mins(1);
const LIST_TIMEOUT: Duration = Duration::from_mins(2);
const MARS_ID: &str = "mars";
const INITRD_COPY: &str = "initrd-check";
const VCONSOLE_IN_IMAGE: &str = "etc/vconsole.conf";
const UPDATE_STAMPS: [&str; 2] = ["/etc/.updated", "/var/.updated"];

#[derive(Debug, thiserror::Error)]
#[error("{check:?}: {error}")]
pub struct CheckFailed {
    pub check: Check,
    pub error: StepError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expected<'install> {
    pub console_keymap: &'install str,
    pub vconsole_conf: bool,
    pub packages: &'install [String],
    pub swap: Option<SwapFile>,
    pub windows_esp: Option<&'install EspWritten>,
    pub scope: Scope,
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
    let scope = expected.scope;
    in_scope(scope, Check::LuksHeader, checks.luks_header()).await?;
    in_scope(scope, Check::LuksSlots, checks.luks_slots()).await?;
    in_scope(scope, Check::Table, checks.table()).await?;
    in_scope(scope, Check::Subvolumes, checks.subvolumes()).await?;
    in_scope(scope, Check::Fstab, checks.fstab()).await?;
    in_scope(scope, Check::BootImageConfig, checks.boot_image_config()).await?;
    in_scope(scope, Check::Splash, checks.splash()).await?;
    checks.boot_image().await?;
    in_scope(scope, Check::Loader, checks.loader()).await?;
    in_scope(scope, Check::WindowsEsp, checks.windows_esp()).await?;
    in_scope(scope, Check::Signatures, checks.signatures()).await?;
    in_scope(scope, Check::SwapFile, checks.swap_file()).await?;
    in_scope(scope, Check::Packages, checks.packages()).await?;
    in_scope(scope, Check::UpdateDone, checks.update_done()).await?;
    Ok(())
}

fn covers(scope: Scope, check: Check) -> bool {
    match scope {
        Scope::Fresh => true,
        Scope::Repair => !matches!(
            check,
            Check::LuksSlots
                | Check::Splash
                | Check::SwapFile
                | Check::Packages
                | Check::UpdateDone
        ),
    }
}

async fn in_scope(
    scope: Scope,
    check: Check,
    work: impl Future<Output = Result<(), StepError>>,
) -> Result<(), CheckFailed> {
    if covers(scope, check) {
        named(check, work).await
    } else {
        Ok(())
    }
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

    fn wrong(&self, what: &str, why: &str) -> StepError {
        failures::not_as_planned(what, why, self.effect())
    }

    async fn run(&self, call: &ToolCall<'_>) -> Result<String, StepError> {
        let output = self.run_output(call).await?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    async fn run_output(&self, call: &ToolCall<'_>) -> Result<ToolOutput, StepError> {
        tool::succeeded(&self.context.runner, call, self.effect()).await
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
        self.run(&ToolCall::new(CRYPTSETUP, &["isLuks", &partition], QUICK))
            .await?;
        let header_uuid = self
            .run(&ToolCall::new(CRYPTSETUP, &["luksUUID", &partition], QUICK))
            .await?;
        if header_uuid.trim() == planned_uuid {
            Ok(())
        } else {
            Err(self.wrong(
                "read the LUKS header",
                &format!("its UUID is {}, not the planned one", header_uuid.trim()),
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
            .map_err(|why| self.wrong("compare the partition table with the plan", &why))
    }

    async fn subvolumes(&self) -> Result<(), StepError> {
        let root = Path::new(self.files.system.root());
        target_mounts::check_subvolume_set(self.context, root, self.expected.scope, self.effect())
            .await
    }

    async fn fstab(&self) -> Result<(), StepError> {
        let fstab = self.files.read_text("/etc/fstab").await?;
        let planned = self.disk.fstab(self.expected.swap);
        match self.expected.scope {
            Scope::Fresh => self.same_text("/etc/fstab", &fstab, &planned)?,
            Scope::Repair => layout::fstab_holds_every_line(&fstab, &planned)
                .map_err(|why| self.wrong("read /etc/fstab", &why))?,
        }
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
                "the command line is the only place that opens the disk, yet one is there",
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
                "it does not choose the mars theme at real pixels",
            ))
        }
    }

    fn same_text(&self, path: &str, found: &str, planned: &str) -> Result<(), StepError> {
        if found == planned {
            Ok(())
        } else {
            Err(self.wrong(&format!("read {path}"), "it differs from the plan"))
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
            error: self.wrong("read the boot image", &why),
        };
        let parsed =
            uki::read_uki(&bytes).map_err(|fault| fail(Check::BootImage, fault.to_string()))?;
        if !parsed.carries_signature {
            return Err(fail(Check::BootImage, "it carries no signature".to_owned()));
        }
        let fix_texts = self
            .hardware_fix_cmdlines()
            .await
            .map_err(|error| CheckFailed {
                check: Check::BootImageCmdline,
                error,
            })?;
        let fix_words: Vec<&str> = fix_texts
            .iter()
            .flat_map(|text| boot_files::cmdline_words(text))
            .collect();
        if !boot_files::is_planned_with_fixes(
            &parsed.cmdline,
            &self.disk.kernel_cmdline(),
            &fix_words,
        ) {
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

    async fn hardware_fix_cmdlines(&self) -> Result<Vec<String>, StepError> {
        if self
            .files
            .status(boot_files::CMDLINE_DROP_INS)
            .await?
            .is_none()
        {
            return Ok(Vec::new());
        }
        let mut texts = Vec::new();
        for name in self.files.names_in(boot_files::CMDLINE_DROP_INS).await? {
            match boot_files::cmdline_drop_in(&name) {
                boot_files::CmdlineDropIn::HardwareFix(id) => {
                    let text = self
                        .files
                        .read_text(&boot_files::hardware_fix_cmdline(id))
                        .await?;
                    texts.push(text);
                }
                boot_files::CmdlineDropIn::Unknown => {
                    return Err(self.wrong(
                        "read the boot image's command line drop-ins",
                        &format!("{name} is no hardware fix's"),
                    ));
                }
                boot_files::CmdlineDropIn::Ignored => {}
            }
        }
        Ok(texts)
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
                &format!("{folder} is missing"),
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
        let mut has_conf = !self.expected.vconsole_conf;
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
                &format!("it lacks {VCONSOLE_IN_IMAGE} or the {keymap_file} keymap"),
            ))
        }
    }

    async fn windows_esp(&self) -> Result<(), StepError> {
        let EspPlace::Windows { .. } = self.disk.esp else {
            return Ok(());
        };
        let Some(written) = self.expected.windows_esp else {
            return Err(self.wrong("compare Windows' ESP", "the install kept no picture of it"));
        };
        let root = PathBuf::from(self.files.system.host_path(layout::ESP_MOUNT_POINT));
        let now = tokio::task::spawn_blocking(move || esp_windows::picture_of(&root))
            .await
            .map_err(|error| self.wrong("read Windows' ESP", &error.to_string()))?
            .map_err(|error| self.wrong("read Windows' ESP", &error.to_string()))?;
        if now == esp_windows::with_ours_added(&written.before, &written.files) {
            Ok(())
        } else {
            Err(self.wrong(
                "compare Windows' ESP",
                "it holds more, less or other than its own files and our two",
            ))
        }
    }

    async fn signatures(&self) -> Result<(), StepError> {
        let verify = sbctl_report::Verify::of(&self.disk.esp);
        let mut args = vec![verify.esp_path.as_str(), SBCTL, "--json", "verify"];
        args.extend(verify.files.iter().map(String::as_str));
        let output = self
            .run_output(&self.files.system.chrooted(ENV, &args, QUICK))
            .await?;
        sbctl_report::all_signed(&output.stdout, &output.stderr, &verify.files)
            .map_err(|why| self.wrong("verify the signatures", &why))
    }

    async fn swap_file(&self) -> Result<(), StepError> {
        let status = self.files.status(layout::SWAP_FILE).await?;
        let Some(swap) = self.expected.swap else {
            return match status {
                None => Ok(()),
                Some(_) => Err(self.wrong("find the swap file", "none was planned")),
            };
        };
        let sized = status.is_some_and(|stat| {
            entries::is_regular_file(&stat) && u64::try_from(stat.st_size).ok() == Some(swap.bytes)
        });
        if !sized {
            return Err(self.wrong("find the swap file", "missing or not the planned size"));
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
                return Err(self.wrong("find the update stamps", &format!("{stamp} is missing")));
            }
        }
        Ok(())
    }
}
