use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::FoundMars;
use mars_install_proto::PlanBody;
use mars_install_proto::Secret;
use mars_install_proto::Terminal;
use mars_install_proto::UndoWhen;
use mars_install_proto::UnlockedMars;
use tokio::io::AsyncReadExt;

use super::check_failure::check_failed;
use super::install_log::described;
use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use super::repair_disk;
use super::repair_disk::MarsDisk;
use super::repair_disk::left_untouched;
use super::repair_disk::refused;
use super::repair_disk::startup_files_written;
use super::repair_disk::untouched;
use crate::journal::DiskJournal;
use crate::journal::InstallId;
use crate::journal::JOURNAL_FORMAT;
use crate::journal::JournalRecord;
use crate::journal::Phase;
use crate::repair::hibernation;
use crate::repair::history;
use crate::runner::ChildFd;
use crate::runner::LockedBytes;
use crate::runner::SecretKind;
use crate::runner::ToolCall;
use crate::state::ProgressSink;
use crate::state::RepairSteps;
use crate::state::UnlockFailed;
use crate::steps::FirmwareEntry;
use crate::steps::Scope;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::boot_setup;
use crate::steps::boot_setup::BootSetup;
use crate::steps::checks;
use crate::steps::checks::Expected;
use crate::steps::firmware_entry;
use crate::steps::format::MAPPER_NAME;
use crate::steps::nodes;
use crate::steps::target;
use crate::steps::target::InstallRun;
use crate::steps::target::InstalledDisk;
use crate::steps::target::TargetSystem;
use crate::steps::target::layout::ESP_MOUNT_POINT;
use crate::steps::target::loader_entry;
use crate::steps::target::loader_entry::MarsEntry;
use crate::steps::tool;

const CRYPTSETUP: &str = "/usr/bin/cryptsetup";
const MOUNT: &str = "/usr/bin/mount";
const UMOUNT: &str = "/usr/bin/umount";
const BOOTCTL: &str = "/usr/bin/bootctl";
const MARS_UNDO: &str = "/usr/lib/mars-undo/mars-undo";
const NSENTER: &str = "/usr/bin/nsenter";
const ARCH_CHROOT: &str = "/usr/bin/arch-chroot";
const QUICK: Duration = Duration::from_secs(30);
const UNLOCK_TIMEOUT: Duration = Duration::from_secs(120);
const UNDO_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const WRONG_KEY: i32 = 2;
const READ_ONLY_TOP: &str = "repair-top";
const TARGET_FOLDER: &str = "target";
const REPAIR_JOURNAL: &str = "repair-journal";
const HISTORY: &str = "@boot-state/history.json";
const SWAP_IN_TOP: &str = "@swap/swapfile";
const VCONSOLE: &str = "/etc/vconsole.conf";
const LOADER_ENTRIES: &str = "/loader/entries";
const HIBERNATE_LOCATION: &str =
    "firmware/efi/efivars/HibernateLocation-8cf2644b-4b0b-428f-9387-6d876050dc67";

pub(super) struct Writable {
    pub(super) mars: MarsDisk,
    pub(super) disk: InstalledDisk,
    pub(super) plan: PlanBody,
    pub(super) target: TargetSystem,
}

impl LiveSteps {
    fn read_only_top(&self) -> PathBuf {
        self.ctx.work_dir.join(READ_ONLY_TOP)
    }

    pub(super) async fn unmount_if_mounted(&self, at: &Path) -> Result<(), StepError> {
        let at = at.display().to_string();
        let call = ToolCall::write(UMOUNT, &["--recursive", &at], QUICK);
        tool::finished(&self.ctx.runner, &call, &untouched()).await?;
        Ok(())
    }

    async fn let_go(&self, mars: &MarsDisk) -> Result<(), StepError> {
        self.unmount_if_mounted(&self.ctx.work_dir.join(TARGET_FOLDER))
            .await?;
        self.unmount_if_mounted(&self.read_only_top()).await?;
        if mars.luks_uuid.is_some() {
            let close = ToolCall::write(CRYPTSETUP, &["close", MAPPER_NAME], QUICK);
            tool::finished(&self.ctx.runner, &close, &untouched()).await?;
        }
        Ok(())
    }

    async fn open_luks(&self, mars: &MarsDisk, secret: &Secret) -> Result<(), UnlockFailed> {
        let key = LockedBytes::copy_of(secret.expose().as_bytes()).map_err(|error| {
            UnlockFailed::Step(refused(
                StepErrorCode::ToolFailed,
                format!("keeping the key out of swap: {error}"),
            ))
        })?;
        let open = ToolCall::write(
            CRYPTSETUP,
            &[
                "open",
                "--key-file",
                "/dev/fd/3",
                &mars.root.node,
                MAPPER_NAME,
            ],
            UNLOCK_TIMEOUT,
        )
        .with_secret(ChildFd::Three, SecretKind::Passphrase, &key);
        let output = tool::finished(&self.ctx.runner, &open, &untouched())
            .await
            .map_err(UnlockFailed::Step)?;
        match output.exit_code {
            0 => Ok(()),
            WRONG_KEY => Err(UnlockFailed::WrongSecret),
            code => Err(UnlockFailed::Step(refused(
                StepErrorCode::ToolFailed,
                format!("cryptsetup open {} exited {code}", mars.root.node),
            ))),
        }
    }

    async fn mount_read_only(&self, mars: &MarsDisk) -> Result<(), StepError> {
        let top = self.read_only_top();
        tokio::fs::create_dir_all(&top).await.map_err(|error| {
            refused(
                StepErrorCode::ToolFailed,
                format!("making {}: {error}", top.display()),
            )
        })?;
        let at = top.display().to_string();
        let device = opened_root(mars);
        let mount = ToolCall::write(
            MOUNT,
            &[
                "--types",
                "btrfs",
                "--options",
                "ro,subvolid=5",
                &device,
                &at,
            ],
            QUICK,
        );
        tool::succeeded(&self.ctx.runner, &mount, &untouched()).await?;
        Ok(())
    }

    pub(super) async fn looked_at(&self, mars: &MarsDisk) -> UnlockedMars {
        let top = self.read_only_top();
        let undo_points = match tokio::fs::read_to_string(top.join(HISTORY)).await {
            Ok(json) => history::undo_points(&json).unwrap_or_else(|error| {
                self.log
                    .line(&format!("reading the update history: {error}"));
                Vec::new()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                self.log
                    .line(&format!("reading the update history: {error}"));
                Vec::new()
            }
        };
        UnlockedMars {
            disk: mars.view.id.clone(),
            hibernated: self.hibernated(&top).await,
            undo_points,
        }
    }

    async fn hibernated(&self, top: &Path) -> bool {
        if self.ctx.system.sys.join(HIBERNATE_LOCATION).exists() {
            return true;
        }
        let mut header = vec![0; hibernation::SWAP_HEADER_BYTES];
        let read = async {
            let mut swap = tokio::fs::File::open(top.join(SWAP_IN_TOP)).await?;
            swap.read_exact(&mut header).await
        };
        let read = read.await;
        read.is_ok() && hibernation::swap_holds_an_image(&header)
    }

    pub(super) async fn writable(&self, unlocked: &UnlockedMars) -> Result<Writable, StepError> {
        let mars = repair_disk::the_mars(&self.ctx, &unlocked.disk).await?;
        if self.looked_at(&mars).await.hibernated {
            return Err(refused(
                StepErrorCode::ToolFailed,
                "Mars is hibernated on this disk".to_owned(),
            ));
        }
        let (disk, plan) = repair_disk::installed_disk(&self.ctx, &mars).await?;
        let target = target::mount_target(&self.ctx, &disk)
            .await
            .map_err(left_untouched)?;
        Ok(Writable {
            mars,
            disk,
            plan,
            target,
        })
    }

    pub(super) async fn done_writing(
        &self,
        writable: &Writable,
        result: Result<(), StepError>,
    ) -> Result<UnlockedMars, StepError> {
        let unmounted = self
            .unmount_if_mounted(Path::new(writable.target.root()))
            .await;
        result?;
        unmounted?;
        Ok(self.looked_at(&writable.mars).await)
    }

    pub(super) async fn boot_and_check(&self, writable: &Writable) -> Result<(), StepError> {
        let target = &writable.target;
        let setup = BootSetup {
            disk: &writable.disk,
            swap: None,
            scope: Scope::Repair,
        };
        boot_setup::set_up_boot(&self.ctx, target, &setup)
            .await
            .map_err(startup_files_written)?;
        let console_keymap = console_keymap(target).await;
        let expected = Expected {
            console_keymap: &console_keymap,
            packages: &[],
            swap: None,
            windows_esp: None,
            scope: Scope::Repair,
        };
        let run = InstallRun {
            folder: InstallRun::LIVE.to_owned(),
        };
        checks::check_install(&self.ctx, target, &run, &writable.disk, &expected)
            .await
            .map_err(|failed| startup_files_written(check_failed(failed)))?;
        self.firmware_entry(writable)
            .await
            .map_err(startup_files_written)
    }

    async fn firmware_entry(&self, writable: &Writable) -> Result<(), StepError> {
        let folder = self.ctx.work_dir.join(REPAIR_JOURNAL);
        let record = JournalRecord {
            format: JOURNAL_FORMAT,
            install_id: InstallId::random(),
            iso_build: self.iso_build.clone(),
            plan: writable.plan.clone(),
            plan_digest: String::new(),
            firmware: None,
            phase: Phase::Checked,
            finished: Vec::new(),
            windows_esp: None,
        };
        let mut journal = DiskJournal::create(&folder, record)
            .await
            .map_err(|error| journal_failed(&error, &untouched()))?;
        let esp_partuuid = writable.disk.esp_partuuid();
        let entry = firmware_entry::add_firmware_entry(&self.ctx, &mut journal, esp_partuuid).await;
        if let Err(error) = journal.remove().await {
            self.log
                .line(&format!("removing the repair journal: {error}"));
        }
        match entry? {
            FirmwareEntry::Added(number) => {
                self.log.line(&format!("firmware entry {number:?} added"));
            }
            FirmwareEntry::Reused(number) => {
                self.log.line(&format!("firmware entry {number:?} reused"));
            }
            FirmwareEntry::RemovablePathOnly { refused: why } => {
                self.log.line(&format!(
                    "the firmware took no entry, so the removable path starts Mars: {}",
                    described(&why)
                ));
            }
        }
        Ok(())
    }

    async fn arm_undo(&self, target: &TargetSystem, snapshot: u32) -> Result<(), StepError> {
        let entries = target.host_path(&format!("{ESP_MOUNT_POINT}{LOADER_ENTRIES}"));
        let names = entry_names(Path::new(&entries)).await;
        let undo_entry = format!("mars-undo-{snapshot}.conf");
        let on_trial = names.iter().any(|name| {
            loader_entry::mars_entry(name) == Some(MarsEntry::Main)
                && loader_entry::entry_id(name) != *name
        });
        let call = if on_trial {
            if !names
                .iter()
                .any(|name| loader_entry::entry_id(name) == undo_entry)
            {
                return Err(refused(
                    StepErrorCode::ToolFailed,
                    format!(
                        "an update is still on trial, so only its own undo entry can start; \
                         there is no {undo_entry}"
                    ),
                ));
            }
            let esp = format!("--esp-path={ESP_MOUNT_POINT}");
            target.chrooted_write(BOOTCTL, &[&esp, "set-oneshot", &undo_entry], QUICK)
        } else {
            let number = snapshot.to_string();
            target.chrooted_write(MARS_UNDO, &["undo-to", &number], UNDO_TIMEOUT)
        };
        tool::succeeded(&self.ctx.runner, &call, &untouched()).await?;
        self.log
            .line(&format!("armed the undo to point {snapshot}"));
        Ok(())
    }
}

pub(super) fn opened_root(mars: &MarsDisk) -> String {
    if mars.luks_uuid.is_some() {
        nodes::mapper_path(MAPPER_NAME)
    } else {
        mars.root.node.clone()
    }
}

async fn console_keymap(target: &TargetSystem) -> String {
    let vconsole = tokio::fs::read_to_string(target.host_path(VCONSOLE))
        .await
        .unwrap_or_default();
    vconsole
        .lines()
        .find_map(|line| line.trim().strip_prefix("KEYMAP="))
        .map(|keymap| keymap.trim_matches('"').to_owned())
        .unwrap_or_default()
}

async fn entry_names(folder: &Path) -> Vec<String> {
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else {
        return Vec::new();
    };
    let mut names = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names
}

impl RepairSteps for LiveSteps {
    async fn find_mars(&self) -> Result<Vec<FoundMars>, StepError> {
        let found = repair_disk::all_mars(&self.ctx).await?;
        for mars in &found {
            self.log.line(&format!(
                "Mars is on {} ({})",
                mars.view.path, mars.root.node
            ));
        }
        Ok(found.iter().map(MarsDisk::found).collect())
    }

    async fn unlock(
        &self,
        found: &FoundMars,
        secret: Option<&Secret>,
    ) -> Result<UnlockedMars, UnlockFailed> {
        let mars = repair_disk::the_mars(&self.ctx, &found.disk)
            .await
            .map_err(UnlockFailed::Step)?;
        self.let_go(&mars).await.map_err(UnlockFailed::Step)?;
        if mars.luks_uuid.is_some() {
            let secret = secret.ok_or(UnlockFailed::WrongSecret)?;
            self.open_luks(&mars, secret).await?;
        }
        self.mount_read_only(&mars)
            .await
            .map_err(UnlockFailed::Step)?;
        let unlocked = self.looked_at(&mars).await;
        self.log.line(&format!(
            "opened Mars on {} read-only: {} undo points{}",
            mars.view.path,
            unlocked.undo_points.len(),
            if unlocked.hibernated {
                ", hibernated"
            } else {
                ""
            }
        ));
        Ok(unlocked)
    }

    async fn fix_startup(&self, unlocked: &UnlockedMars) -> Result<UnlockedMars, StepError> {
        let writable = self.writable(unlocked).await?;
        let fixed = self.boot_and_check(&writable).await;
        self.done_writing(&writable, fixed).await
    }

    async fn undo_to(
        &self,
        unlocked: &UnlockedMars,
        snapshot: u32,
        when: UndoWhen,
    ) -> Result<UnlockedMars, StepError> {
        let writable = self.writable(unlocked).await?;
        let armed = self.arm_undo(&writable.target, snapshot).await;
        if when == UndoWhen::Now && armed.is_ok() {
            self.log
                .line("the undo starts with the next start, which the front end asks for now");
        }
        self.done_writing(&writable, armed).await
    }

    async fn reinstall_keeping_files(
        &self,
        unlocked: &UnlockedMars,
        progress: ProgressSink<'_>,
    ) -> Result<UnlockedMars, StepError> {
        self.reinstall(unlocked, progress).await
    }

    async fn open_terminal(&self, unlocked: &UnlockedMars) -> Result<Terminal, StepError> {
        let writable = self.writable(unlocked).await?;
        let engine = std::process::id().to_string();
        let argv = [
            NSENTER,
            "--target",
            &engine,
            "--mount",
            "--",
            ARCH_CHROOT,
            writable.target.root(),
        ];
        Ok(Terminal {
            argv: argv.iter().map(|word| (*word).to_owned()).collect(),
        })
    }

    async fn lock(&self, unlocked: &UnlockedMars) -> Result<(), StepError> {
        let mars = repair_disk::the_mars(&self.ctx, &unlocked.disk).await?;
        self.let_go(&mars).await?;
        self.log.line(&format!("closed Mars on {}", mars.view.path));
        Ok(())
    }
}
