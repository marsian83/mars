use std::time::Duration;

use mars_install_proto::FoundMars;
use mars_install_proto::Secret;
use mars_install_proto::UndoWhen;
use mars_install_proto::UnlockedMars;

use super::live_steps::LiveSteps;
use super::repair_boot::mounts_the_found_partitions;
use super::repair_disk;
use super::repair_disk::MarsDisk;
use super::repair_disk::refused;
use super::repair_disk::untouched;
use super::tools::CRYPTSETUP;
use super::write_access;
use crate::runner::ChildFd;
use crate::runner::LockedBytes;
use crate::runner::SecretKind;
use crate::runner::ToolCall;
use crate::state::ProgressSink;
use crate::state::RepairSteps;
use crate::state::TerminalClose;
use crate::state::UnlockFailed;
use crate::state::VtSink;
use crate::steps::StepError;
use crate::steps::format::MAPPER_NAME;
use crate::steps::tool;
use mars_install_proto::ErrorCode;

const UNLOCK_TIMEOUT: Duration = Duration::from_mins(2);
const WRONG_KEY: i32 = 2;

impl LiveSteps {
    async fn open_luks(&self, mars: &MarsDisk, secret: &Secret) -> Result<(), UnlockFailed> {
        let key = LockedBytes::copy_of(secret.expose().as_bytes()).map_err(|error| {
            UnlockFailed::Step(refused(
                ErrorCode::ToolFailed,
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
        let flipped = write_access::made_writable(&self.ctx, &[&mars.root.node], &untouched())
            .await
            .map_err(UnlockFailed::Step)?;
        let opened = tool::finished(&self.ctx.runner, &open, &untouched()).await;
        write_access::back_to_read_only(&self.ctx, &flipped, &untouched())
            .await
            .map_err(UnlockFailed::Step)?;
        let output = opened.map_err(UnlockFailed::Step)?;
        match output.exit_code {
            0 => Ok(()),
            WRONG_KEY => Err(UnlockFailed::WrongSecret),
            code => Err(UnlockFailed::Step(refused(
                ErrorCode::ToolFailed,
                format!("cryptsetup open {} exited {code}", mars.root.node),
            ))),
        }
    }

    async fn opened_read_only(
        &self,
        mars: &MarsDisk,
        secret: Option<&Secret>,
    ) -> Result<UnlockedMars, UnlockFailed> {
        if mars.luks_uuid.is_some() {
            let secret = secret.ok_or(UnlockFailed::WrongSecret)?;
            self.open_luks(mars, secret).await?;
        }
        if self.hibernate_location_set() {
            return Ok(UnlockedMars {
                disk: mars.view.id.clone(),
                hibernated: true,
                undo_points: Vec::new(),
            });
        }
        self.mount_read_only(mars)
            .await
            .map_err(UnlockFailed::Step)?;
        Ok(self.looked_at(mars).await)
    }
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
        self.released_before_unlock().await;
        let unlocked = self.opened_read_only(&mars, secret).await?;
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
        let fixed = match mounts_the_found_partitions(&writable).await {
            Ok(()) => self.boot_and_check(&writable).await,
            Err(error) => Err(error),
        };
        self.done_writing(&writable, unlocked, fixed).await
    }

    async fn undo_to(
        &self,
        unlocked: &UnlockedMars,
        snapshot: u32,
        when: UndoWhen,
    ) -> Result<UnlockedMars, StepError> {
        let writable = self.writable(unlocked).await?;
        let armed = self.arm_undo(&writable, snapshot).await;
        if when == UndoWhen::Now && armed.is_ok() {
            self.log
                .line("the undo starts with the next start, which the engine asks for now");
        }
        self.done_writing(&writable, unlocked, armed).await
    }

    async fn reinstall_keeping_files(
        &self,
        unlocked: &UnlockedMars,
        progress: ProgressSink<'_>,
    ) -> Result<UnlockedMars, StepError> {
        self.reinstall(unlocked, progress).await
    }

    async fn open_terminal(
        &self,
        unlocked: &UnlockedMars,
        opened_on: VtSink<'_>,
        close: TerminalClose,
    ) -> Result<(), StepError> {
        let writable = self.writable(unlocked).await?;
        let ran = self
            .shell_on_a_free_console(&writable.target, opened_on, close)
            .await;
        self.done_writing(&writable, unlocked, ran).await?;
        Ok(())
    }

    async fn lock(&self) -> Result<(), StepError> {
        self.released().await?;
        self.log.line("closed Mars");
        Ok(())
    }
}
