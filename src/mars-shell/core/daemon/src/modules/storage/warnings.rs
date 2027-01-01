mod failing;
mod memory;
mod nearly_full;
mod notes;
mod smart;
mod space;
mod starting;

pub(super) use nearly_full::is_low;
pub(super) use space::this_machine;

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tokio::task;
use tokio::time::Instant;

use super::disks::Disk;
use super::private_file;
use crate::module::Ctx;
use crate::modules::idle;
use crate::util::bus_call::CallError;
use crate::util::disk_space::DiskSpace;
use failing::Drive;
pub(super) use failing::Health;
use memory::{DiskMemory, Memory, Moment};
use notes::{ABOUT_A_DISK, ABOUT_A_DRIVE};
use smart::Reach;
use space::SpaceLook;

const BATTERY: &str = "power.battery";
const SPACE_EVERY: Duration = Duration::from_mins(1);
const HEALTH_FIRST_AFTER: Duration = starting::SETTLED_AFTER;
const HEALTH_AGAIN_AFTER_NO_ANSWER: Duration = Duration::from_mins(30);
const HEALTH_EVERY: Duration = Duration::from_hours(6);

pub(super) struct Warnings {
    ctx: Ctx,
    memory: Memory,
    is_unsaved: bool,
    said: BTreeSet<String>,
    space: SpaceLook,
    disks: Vec<Disk>,
    space_due: Instant,
    health_due: SystemTime,
    started: Instant,
    told_no_word: bool,
}

fn is_due(due: SystemTime, now: SystemTime) -> bool {
    match due.duration_since(now) {
        Ok(left) => left > HEALTH_EVERY,
        Err(_) => true,
    }
}

fn only_in_the_panel(mut note: Value) -> Value {
    note["no_toast"] = json!(true);
    note
}

impl Warnings {
    pub(super) async fn remembered(ctx: Ctx) -> anyhow::Result<Warnings> {
        let memory = task::spawn_blocking(|| private_file::load(&memory::file())).await?;
        Ok(Warnings {
            ctx,
            memory,
            is_unsaved: false,
            said: BTreeSet::new(),
            space: SpaceLook::default(),
            disks: Vec::new(),
            space_due: Instant::now(),
            health_due: SystemTime::now() + HEALTH_FIRST_AFTER,
            started: Instant::now(),
            told_no_word: false,
        })
    }

    pub(super) async fn look_if_due(&mut self) -> anyhow::Result<()> {
        if Instant::now() >= self.space_due {
            self.look_at_space().await?;
        }
        if is_due(self.health_due, SystemTime::now()) {
            self.look_at_health().await?;
        }
        Ok(())
    }

    pub(super) async fn look_now(&mut self) -> anyhow::Result<()> {
        self.look_at_space().await?;
        self.look_at_health().await
    }

    #[must_use]
    pub(super) fn where_a_click_goes(&self, key: &str) -> (&'static str, &'static str, Value) {
        notes::where_a_click_goes(key, &self.disks)
    }

    pub(super) async fn note_closed(&mut self, key: &str) -> anyhow::Result<()> {
        let mut memory = self.memory.clone();
        if let Some(disk) = key
            .strip_prefix(ABOUT_A_DISK)
            .and_then(|id| memory.nearly_full.get_mut(id))
        {
            disk.dismissed = true;
        }
        if let Some(drive) = key
            .strip_prefix(ABOUT_A_DRIVE)
            .and_then(|id| memory.drives.get_mut(id))
        {
            drive.dismissed = true;
        }
        self.remember(memory).await
    }

    pub(super) async fn health_of(&self, partitions: &BTreeSet<String>) -> Option<Health> {
        let drives = smart::read(Reach::IfRunning).await.unwrap_or_default();
        let holding = drives
            .iter()
            .filter(|drive| !drive.blocks.is_disjoint(partitions));
        let remembered = holding.map(|drive| {
            let before = self.memory.drives.get(&drive.id);
            (drive, before.cloned().unwrap_or_default())
        });
        failing::worst(remembered, SystemTime::now())
    }

    async fn look_at_space(&mut self) -> anyhow::Result<()> {
        self.space_due = Instant::now() + SPACE_EVERY;
        let Some(spaces) = self.space.now().await? else {
            return Ok(());
        };
        let mut memory = self.memory.clone();
        for (id, disk) in &mut memory.nearly_full {
            if !disk.dismissed && !spaces.iter().any(|(here, _)| here.id == *id) {
                self.withdraw(&format!("{ABOUT_A_DISK}{id}"));
                disk.dismissed = true;
            }
        }
        for (disk, space) in &spaces {
            if let Some(space) = space {
                self.judge(disk, *space, &mut memory);
            }
        }
        self.disks = spaces.into_iter().map(|(disk, _)| disk).collect();
        self.remember(memory).await
    }

    fn judge(&mut self, disk: &Disk, space: DiskSpace, memory: &mut Memory) {
        let before = memory.nearly_full.get(&disk.id).copied();
        let free_when_told = before.map(|before| before.free_when_told);
        let note = || notes::nearly_full(disk, space);
        match nearly_full::judge(space, free_when_told) {
            nearly_full::Verdict::Nothing => {}
            nearly_full::Verdict::Warn => {
                if self.post(note()) {
                    let told = DiskMemory {
                        free_when_told: space.free,
                        dismissed: false,
                    };
                    memory.nearly_full.insert(disk.id.clone(), told);
                }
            }
            nearly_full::Verdict::StillTrue => {
                if before.is_some_and(|before| !before.dismissed) {
                    self.put_back_once(note());
                }
            }
            nearly_full::Verdict::Eased => {
                self.withdraw(&format!("{ABOUT_A_DISK}{}", disk.id));
                memory.nearly_full.remove(&disk.id);
            }
        }
    }

    async fn look_at_health(&mut self) -> anyhow::Result<()> {
        let now = SystemTime::now();
        self.health_due = now + HEALTH_EVERY;
        let mut read = smart::read(Reach::IfRunning).await;
        let mut started_at = None;
        if read.as_ref().is_err_and(CallError::is_not_running) {
            let machine = this_machine();
            let has_a_drive =
                task::spawn_blocking(move || machine.has_a_drive_that_tells_its_health());
            if !has_a_drive.await? {
                return Ok(());
            }
            if self.may_start_udisks(now).await {
                started_at = Some(Moment::of(now));
                read = smart::read(Reach::Starting).await;
            }
        }
        let mut memory = self.memory.clone();
        memory.udisks_started_at = started_at.unwrap_or(memory.udisks_started_at);
        let drives = self.logged_once(read);
        if drives.is_empty() {
            self.health_due = now + HEALTH_AGAIN_AFTER_NO_ANSWER;
        } else {
            memory.health_read_at = Moment::of(now);
        }
        for drive in &drives {
            let remembered = memory.drives.entry(drive.id.clone()).or_default();
            let look = failing::look(drive, remembered, now);
            let is_kept = match look.verdict {
                failing::Verdict::Nothing => true,
                failing::Verdict::Warn => self.post(notes::failing(drive, look.is_sure)),
                failing::Verdict::StillTrue => {
                    self.put_back_once(notes::failing(drive, look.is_sure));
                    true
                }
            };
            if is_kept {
                *remembered = look.remembered;
            }
        }
        memory.forget_healthy_drives_long_gone(Moment::of(now));
        self.remember(memory).await
    }

    fn logged_once(&mut self, read: Result<Vec<Drive>, CallError>) -> Vec<Drive> {
        let error = read.as_ref().err();
        if let Some(error) = error
            && !self.told_no_word
        {
            log::info!("storage: no word on the drives' health: {error}");
        }
        self.told_no_word = error.is_some();
        read.unwrap_or_default()
    }

    async fn may_start_udisks(&self, now: SystemTime) -> bool {
        if self.ctx.acting().is_err() {
            return false;
        }
        let levels = idle::battery_levels_now(&self.ctx).await;
        let battery = self.ctx.hub.get(BATTERY);
        let saves_power = battery.is_some_and(|battery| starting::saves_power(&battery, levels));
        starting::may_start_udisks(&self.memory, self.started.elapsed(), saves_power, now)
    }

    fn post(&mut self, note: Value) -> bool {
        let key = note["key"].as_str().unwrap_or_default().to_string();
        let told = self.told("notify.post", note);
        if told {
            self.said.insert(key);
        }
        told
    }

    fn put_back_once(&mut self, note: Value) {
        let was_said = note["key"]
            .as_str()
            .is_some_and(|key| self.said.contains(key));
        if !was_said {
            self.post(only_in_the_panel(note));
        }
    }

    fn withdraw(&self, key: &str) {
        self.told("notify.withdraw", json!({"key": key}));
    }

    fn told(&self, verb: &str, note: Value) -> bool {
        if self.ctx.acting().is_err() {
            log::info!("storage (observing): would {verb}");
            return true;
        }
        let told = self.ctx.hub.tell("notify", verb, note);
        if !told {
            log::info!("storage: no notifications here");
        }
        told
    }

    async fn remember(&mut self, memory: Memory) -> anyhow::Result<()> {
        let is_new = memory != self.memory;
        self.memory = memory.clone();
        if self.ctx.acting().is_err() {
            return Ok(());
        }
        if !is_new && !self.is_unsaved {
            return Ok(());
        }
        let file = memory::file();
        let saved = task::spawn_blocking(move || private_file::save(&file, &memory)).await?;
        if let Err(error) = &saved
            && !self.is_unsaved
        {
            log::warn!("storage: what was warned about isn't saved yet: {error}");
        }
        self.is_unsaved = saved.is_err();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    #[test]
    fn a_look_at_the_drives_is_due_in_time_and_after_the_clock_was_turned_back() {
        let now = UNIX_EPOCH + Duration::from_hours(1000);
        assert!(!is_due(now + HEALTH_EVERY, now));
        assert!(is_due(now, now + Duration::from_secs(1)));
        assert!(is_due(now + Duration::from_hours(48), now));
    }
}
