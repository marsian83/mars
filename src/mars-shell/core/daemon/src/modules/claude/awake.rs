use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use std::time::SystemTime;

use tokio::time::Instant;

use crate::module::Ctx;
use crate::modules::idle;
use crate::util::battery;
use crate::util::battery::Batteries;
use crate::util::charge::Levels;
use crate::util::cpu_sensor::cpu_celsius;
use crate::util::lid;
use crate::util::remove_if_present;
use crate::util::spawn_detached;

pub(super) const SLEEP_DUE_FILE_NAME: &str = "sleep-due";
pub(super) const LID_AWAKE_FILE_NAME: &str = "lid-awake";
const BUSY_FILE_NAME: &str = "claude-busy";
const SLEEP_PROGRAM: &str = "mars-sleep";
const GRACE: Duration = Duration::from_mins(1);
const CHECK_EVERY: Duration = Duration::from_secs(30);
const HOLD_AT_MOST: Duration = Duration::from_hours(3);
const HOT_CELSIUS: f64 = 90.0;
const HOT_CHECKS_IN_A_ROW: u32 = 3;
const SYSTEM_ROOT: &str = "/";

#[derive(PartialEq, Eq)]
enum BusyFile {
    NotWrittenYet,
    Absent,
    Says(String),
}

pub(super) struct Awake {
    pub dir: PathBuf,
    busy_file: BusyFile,
    pub grace_at: Option<Instant>,
    pub check_at: Option<Instant>,
    hot_checks: u32,
}

impl Awake {
    pub(super) fn new(dir: PathBuf) -> Awake {
        fs::create_dir_all(&dir).ok();
        Awake {
            dir,
            busy_file: BusyFile::NotWrittenYet,
            grace_at: None,
            check_at: None,
            hot_checks: 0,
        }
    }

    fn sleep_due(&self) -> PathBuf {
        self.dir.join(SLEEP_DUE_FILE_NAME)
    }

    pub(super) fn lid_awake(&self) -> bool {
        self.dir.join(LID_AWAKE_FILE_NAME).exists()
    }

    pub(super) fn set_lid_awake(&self, on: bool) -> io::Result<()> {
        let armed = self.dir.join(LID_AWAKE_FILE_NAME);
        if on {
            fs::create_dir_all(&self.dir)?;
            fs::write(armed, b"")
        } else {
            remove_if_present(&armed)
        }
    }

    pub(super) fn update(&mut self, busy_here: usize, lock_line: Option<String>) {
        self.write_lock_line(lock_line);
        let due = self.sleep_due().exists();
        let busy = busy_here > 0;
        if due && !busy {
            self.grace_at.get_or_insert(Instant::now() + GRACE);
        } else {
            self.grace_at = None;
        }
        if due && busy {
            if self.check_at.is_none() {
                self.hot_checks = 0;
                self.check_at = Some(Instant::now() + CHECK_EVERY);
            }
        } else {
            self.check_at = None;
        }
    }

    fn write_lock_line(&mut self, line: Option<String>) {
        let wanted = line.map_or(BusyFile::Absent, BusyFile::Says);
        if self.busy_file == wanted {
            return;
        }
        let path = self.dir.join(BUSY_FILE_NAME);
        let result = match &wanted {
            BusyFile::Says(text) => replace_file(&path, &format!("{text}\n")),
            BusyFile::Absent | BusyFile::NotWrittenYet => remove_if_present(&path),
        };
        match result {
            Ok(()) => self.busy_file = wanted,
            Err(error) => log::warn!("{}: {error}", path.display()),
        }
    }

    pub(super) fn grace_over(&mut self, ctx: &Ctx, busy_here: usize) {
        self.grace_at = None;
        if self.sleep_due().exists() && busy_here == 0 {
            self.sleep(ctx);
        }
    }

    pub(super) async fn check_while_held(&mut self, ctx: &Ctx) {
        let Some(held) = self.held_for() else {
            self.check_at = None;
            return;
        };
        let root = Path::new(SYSTEM_ROOT);
        let hot = lid::is_shut(root) && cpu_celsius(root).is_some_and(|c| c >= HOT_CELSIUS);
        self.hot_checks = if hot { self.hot_checks + 1 } else { 0 };
        let levels = idle::starting_battery_levels(ctx).await;
        if held > HOLD_AT_MOST || battery_low(levels) || self.hot_checks >= HOT_CHECKS_IN_A_ROW {
            self.check_at = None;
            self.sleep(ctx);
            return;
        }
        self.check_at = Some(Instant::now() + CHECK_EVERY);
    }

    fn held_for(&self) -> Option<Duration> {
        let since = fs::metadata(self.sleep_due()).ok()?.modified().ok()?;
        Some(SystemTime::now().duration_since(since).unwrap_or_default())
    }

    fn sleep(&mut self, ctx: &Ctx) {
        if ctx.acting().is_err() {
            log::info!("sleep is due and Claude is done: an observing core leaves it");
            return;
        }
        if let Err(error) = remove_if_present(&self.sleep_due()) {
            log::warn!("{SLEEP_DUE_FILE_NAME}: {error}");
        }
        if let Err(error) = spawn_detached(Command::new(SLEEP_PROGRAM)) {
            log::warn!("starting {SLEEP_PROGRAM}: {error}");
        }
    }
}

fn replace_file(path: &Path, text: &str) -> io::Result<()> {
    let partial = path.with_extension("tmp");
    fs::write(&partial, text)?;
    fs::rename(partial, path)
}

fn battery_low(levels: Levels) -> bool {
    Batteries::read(Path::new(battery::POWER_SUPPLIES)).is_some_and(|batteries| {
        batteries.status() == battery::DISCHARGING && levels.is_low(batteries.percent())
    })
}
