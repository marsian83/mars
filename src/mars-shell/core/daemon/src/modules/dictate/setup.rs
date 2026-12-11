use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use super::gpu_runtime::{self, GpuRuntime, RunEnd, SetUp};
use super::install_unit::{self, UserInstallUnit};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::activity;
use crate::util;
use crate::util::inotify::{self, Event, Inotify};
use crate::util::installed_package;
use crate::util::memory_info::MemoryBytes;
use crate::util::user_manager::JobError;
use crate::util::xdg;

pub(super) const TOPIC: &str = "dictate.setup";
pub(super) const DATA_FILES: [&str; 2] = [READY_FILE, CLEANUP_OFF_FILE];
pub(super) const TURN_ON: &str = "dictate.turn_on";
pub(super) const TURN_OFF: &str = "dictate.turn_off";
pub(super) const SWITCHED: &str = "dictate.switched";
pub(super) const RETEST: &str = "dictate.retest";
pub(super) const SET_UP_GPU: &str = "dictate.set_up_gpu";
const READY_FILE: &str = "ready";
const CLEANUP_OFF_FILE: &str = "cleanup-off";
const DICTATE: &str = "mars-dictate";
const MODULE: &str = "dictate";
const FEATURE_SWITCH: &str = "activity.feature";
const FEATURE: &str = "dictation";
const CACHE_FOLDER: &str = "mars-dictate";
const PROGRESS_FILE: &str = "install.json";
const NEEDED_MEMORY_BYTES: u64 = 7 * 1024 * 1024 * 1024;
const CPU_INFO: &str = "/proc/cpuinfo";
const NEEDED_CPU_FLAG: &str = "avx2";
const DATABASE_SETTLE: Duration = Duration::from_millis(500);

pub(super) type GpuRunEnded = Result<(), JobError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    Download,
    Convert,
    Compile,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub(super) struct InstallProgress {
    phase: Option<Phase>,
    #[serde(default)]
    done: u64,
    #[serde(default)]
    total: u64,
    #[serde(default)]
    message: String,
}

impl InstallProgress {
    #[must_use]
    pub(super) fn from_file_text(text: &[u8]) -> InstallProgress {
        serde_json::from_slice(text).unwrap_or_default()
    }

    fn read(file: &Path) -> InstallProgress {
        fs::read(file)
            .map(|text| InstallProgress::from_file_text(&text))
            .unwrap_or_default()
    }

    #[must_use]
    pub(super) fn share(&self) -> Option<f64> {
        let downloading = self.phase == Some(Phase::Download) && self.total > 0;
        downloading.then(|| (self.done as f64 / self.total as f64).clamp(0.0, 1.0))
    }

    #[must_use]
    fn message(&self) -> Option<&str> {
        Some(self.message.as_str()).filter(|message| !message.is_empty())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lack {
    Memory,
    Processor,
}

impl Lack {
    #[must_use]
    pub(super) fn of(memory_bytes: u64, cpu_info: &str) -> Option<Lack> {
        if memory_bytes < NEEDED_MEMORY_BYTES {
            Some(Lack::Memory)
        } else if !has_cpu_flag(cpu_info, NEEDED_CPU_FLAG) {
            Some(Lack::Processor)
        } else {
            None
        }
    }

    fn read() -> Option<Lack> {
        let cpu_info = fs::read_to_string(CPU_INFO).unwrap_or_default();
        Lack::of(MemoryBytes::read().total, &cpu_info)
    }

    fn words(self) -> &'static str {
        match self {
            Lack::Memory => "Dictation needs 8 GB of memory.",
            Lack::Processor => "Dictation needs a newer processor.",
        }
    }
}

fn has_cpu_flag(cpu_info: &str, flag: &str) -> bool {
    cpu_info
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| key.trim() == "flags")
        .any(|(_, flags)| flags.split_whitespace().any(|each| each == flag))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Facts {
    pub(super) lacking: Option<Lack>,
    pub(super) on: bool,
    pub(super) ready: bool,
    pub(super) gpu_runtime: GpuRuntime,
}

impl Facts {
    #[must_use]
    fn dictation_ready(self) -> bool {
        self.lacking.is_none() && self.on && self.ready
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum SetupState {
    Unsupported,
    Off,
    Installing,
    Failed,
    Ready,
}

impl SetupState {
    #[must_use]
    pub(super) fn of(facts: Facts, progress: &InstallProgress) -> SetupState {
        if facts.lacking.is_some() {
            SetupState::Unsupported
        } else if !facts.on {
            SetupState::Off
        } else if facts.ready {
            SetupState::Ready
        } else if progress.phase == Some(Phase::Failed) {
            SetupState::Failed
        } else {
            SetupState::Installing
        }
    }
}

#[must_use]
pub(super) fn setup_json(
    facts: Facts,
    progress: &InstallProgress,
    cleanup_off: Option<&str>,
) -> Value {
    let state = SetupState::of(facts, progress);
    let share = progress.share().filter(|_| state == SetupState::Installing);
    let message = match (state, facts.lacking) {
        (SetupState::Unsupported, Some(lack)) => Some(lack.words()),
        (SetupState::Failed, _) => progress.message(),
        _ => None,
    };
    let cleanup_off = cleanup_off.filter(|_| state == SetupState::Ready);
    let gpu_support = facts
        .gpu_runtime
        .shown()
        .filter(|_| state == SetupState::Ready)
        .map(|shown| {
            json!({
                "state": shown,
                "packages": gpu_runtime::PACKAGES,
                "share": progress
                    .share()
                    .filter(|_| facts.gpu_runtime == GpuRuntime::SettingUp),
            })
        });
    json!({
        "state": state,
        "share": share,
        "message": message,
        "cleanup_off": cleanup_off,
        "gpu_support": gpu_support,
    })
}

fn read_cleanup_off(file: &Path) -> Option<String> {
    let why = fs::read_to_string(file).ok()?;
    Some(why.trim().to_owned()).filter(|why| !why.is_empty())
}

struct SetupWatch {
    inotify: Inotify,
    progress_folder: i32,
    database: Option<i32>,
}

pub(super) struct Setup {
    ctx: Ctx,
    facts: Facts,
    ready_file: PathBuf,
    cleanup_off_file: PathBuf,
    cleanup_off: Option<String>,
    progress_file: PathBuf,
    system_root: PathBuf,
    local_database: PathBuf,
    watch: Option<SetupWatch>,
    database_settles_at: Option<Instant>,
    gpu_run_ends: UnboundedSender<GpuRunEnded>,
}

impl Setup {
    pub(super) fn new(
        ctx: Ctx,
        data_dir: &Path,
        gpu_run_ends: UnboundedSender<GpuRunEnded>,
    ) -> Setup {
        let ready_file = data_dir.join(READY_FILE);
        let cleanup_off_file = data_dir.join(CLEANUP_OFF_FILE);
        let system_root = util::system_root();
        let local_database =
            installed_package::local_database(&installed_package::pacman_database(&system_root));
        let setup = Setup {
            ctx,
            facts: Facts {
                lacking: Lack::read(),
                on: !activity::module_switched_off(MODULE),
                ready: ready_file.exists(),
                gpu_runtime: GpuRuntime::NotOffered,
            },
            ready_file,
            cleanup_off: read_cleanup_off(&cleanup_off_file),
            cleanup_off_file,
            progress_file: xdg::cache().join(CACHE_FOLDER).join(PROGRESS_FILE),
            system_root,
            local_database,
            watch: None,
            database_settles_at: None,
            gpu_run_ends,
        };
        setup.publish();
        setup
    }

    pub(super) fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    pub(super) async fn events(&self) -> io::Result<Vec<Event>> {
        match &self.watch {
            Some(watch) => watch.inotify.events().await,
            None => std::future::pending().await,
        }
    }

    pub(super) fn database_settles_at(&self) -> Option<Instant> {
        self.database_settles_at
    }

    pub(super) fn set_followed(&mut self, followed: bool) {
        if !followed {
            self.watch = None;
            self.database_settles_at = None;
            return;
        }
        if self.watch.is_none() {
            self.watch = watch_progress(&self.progress_file);
            self.follow_database();
            self.publish();
        }
    }

    pub(super) fn files_changed(&mut self, events: &[Event]) {
        let Some(watch) = &self.watch else { return };
        let progress_touched = events.iter().any(|event| {
            event.wd == watch.progress_folder && event.name_text() == Some(PROGRESS_FILE)
        });
        let database_touched = events.iter().any(|event| Some(event.wd) == watch.database);
        if database_touched {
            self.database_settles_at = Some(Instant::now() + DATABASE_SETTLE);
        }
        if progress_touched {
            self.publish();
        }
    }

    pub(super) fn database_settled(&mut self) {
        self.database_settles_at = None;
        self.read_gpu_runtime();
        self.publish();
    }

    pub(super) fn data_changed(&mut self) {
        self.facts.ready = self.ready_file.exists();
        self.cleanup_off = read_cleanup_off(&self.cleanup_off_file);
        self.follow_database();
        self.publish();
    }

    pub(super) fn switched(&mut self, cmd: Cmd) {
        self.facts.on = !activity::module_switched_off(MODULE);
        self.facts.gpu_runtime = self.facts.gpu_runtime.after_switch();
        self.follow_database();
        self.publish();
        cmd.reply.ok(json!({}));
    }

    pub(super) fn turn_on(&self, cmd: Cmd) {
        if let Some(lack) = self.facts.lacking {
            return cmd.reply.err(CmdError::unavailable(lack.words().into()));
        }
        if let Err(denied) = self.ctx.acting() {
            return cmd.reply.err(denied);
        }
        self.set_feature_on(cmd, true);
    }

    pub(super) fn turn_off(&self, cmd: Cmd) {
        if let Err(denied) = self.ctx.acting() {
            return cmd.reply.err(denied);
        }
        self.set_feature_on(cmd, false);
    }

    pub(super) fn retest(&self, cmd: Cmd) {
        if let Err(denied) = self.ctx.acting() {
            return cmd.reply.err(denied);
        }
        self.ctx.spawn(async move {
            let ran = tokio::process::Command::new(DICTATE)
                .arg("retest")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()
                .await;
            cmd.reply.send(match ran {
                Ok(output) if output.status.success() => Ok(json!({})),
                Ok(output) => Err(CmdError::new(
                    "failed",
                    String::from_utf8_lossy(&output.stderr).trim().to_owned(),
                )),
                Err(error) => Err(CmdError::unavailable(format!("{DICTATE}: {error}"))),
            });
        });
    }

    pub(super) fn set_up_gpu(&mut self, cmd: Cmd) {
        if let Err(denied) = self.ctx.acting() {
            return cmd.reply.err(denied);
        }
        if self.facts.gpu_runtime != GpuRuntime::Failed {
            return cmd.reply.err(CmdError::unavailable(
                "GPU support isn't waiting to be set up again".into(),
            ));
        }
        self.facts.gpu_runtime = GpuRuntime::SettingUp;
        self.start_gpu_run();
        self.publish();
        cmd.reply.ok(json!({}));
    }

    pub(super) fn gpu_run_ended(&mut self, ended: GpuRunEnded) {
        let end = match ended {
            Ok(()) => RunEnd::Done,
            Err(error) => {
                log::warn!("dictate: setting up GPU support: {error}");
                RunEnd::Failed
            }
        };
        self.facts.gpu_runtime = self.facts.gpu_runtime.after_run(end);
        self.publish();
    }

    fn follow_database(&mut self) {
        let wanted = self.facts.dictation_ready();
        let Some(watch) = &mut self.watch else { return };
        match (watch.database, wanted) {
            (None, true) => {
                watch.database = watch
                    .inotify
                    .add(&self.local_database, inotify::dir_changes())
                    .inspect_err(|error| {
                        log::info!("dictate: not watching pacman's database: {error}");
                    })
                    .ok();
            }
            (Some(database), false) => {
                watch.inotify.remove(database);
                watch.database = None;
                self.database_settles_at = None;
                return;
            }
            (Some(_), true) | (None, false) => return,
        }
        self.read_gpu_runtime();
    }

    fn read_gpu_runtime(&mut self) {
        let found = GpuRuntime::read(&self.system_root, &self.local_database);
        let set_up = if self.facts.on && self.ctx.acting().is_ok() {
            SetUp::Allowed
        } else {
            SetUp::NotAllowed
        };
        let before = self.facts.gpu_runtime;
        self.facts.gpu_runtime = before.after_reading(found, set_up);
        if before != GpuRuntime::SettingUp && self.facts.gpu_runtime == GpuRuntime::SettingUp {
            self.start_gpu_run();
        }
    }

    fn start_gpu_run(&self) {
        let ends = self.gpu_run_ends.clone();
        self.ctx.spawn(async move {
            let ended = install_unit::ran_after_any_going(&UserInstallUnit).await;
            util::send_if_listening(&ends, ended);
        });
    }

    fn set_feature_on(&self, cmd: Cmd, on: bool) {
        let switched = self
            .ctx
            .hub
            .ask(FEATURE_SWITCH, json!({"id": FEATURE, "on": on}));
        self.ctx.spawn(async move {
            let answer = switched
                .await
                .unwrap_or_else(|_| Err(CmdError::unavailable("activity is restarting".into())));
            cmd.reply.send(answer.map(|_| json!({})));
        });
    }

    fn publish(&self) {
        let progress = InstallProgress::read(&self.progress_file);
        let cleanup_off = self.cleanup_off.as_deref();
        self.ctx
            .state(TOPIC, setup_json(self.facts, &progress, cleanup_off));
    }
}

fn watch_progress(file: &Path) -> Option<SetupWatch> {
    let folder = file.parent()?;
    fs::create_dir_all(folder).ok()?;
    let inotify = Inotify::new().ok()?;
    let progress_folder = inotify.add(folder, inotify::dir_changes()).ok()?;
    Some(SetupWatch {
        inotify,
        progress_folder,
        database: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Facts = Facts {
        lacking: None,
        on: true,
        ready: false,
        gpu_runtime: GpuRuntime::NotOffered,
    };

    fn progress(text: &str) -> InstallProgress {
        InstallProgress::from_file_text(text.as_bytes())
    }

    #[test]
    fn a_download_shares_its_bytes_and_other_phases_have_no_share() {
        let downloading = progress(r#"{"phase": "download", "done": 250, "total": 1000}"#);
        assert_eq!(
            setup_json(ON, &downloading, None),
            json!({"state": "installing", "share": 0.25, "message": null, "cleanup_off": null, "gpu_support": null})
        );
        let converting = progress(r#"{"phase": "convert", "done": 0, "total": 0}"#);
        assert_eq!(converting.share(), None);
        let size_unknown = progress(r#"{"phase": "download", "done": 0, "total": 0}"#);
        assert_eq!(size_unknown.share(), None);
        let overshot = progress(r#"{"phase": "download", "done": 1200, "total": 1000}"#);
        assert_eq!(overshot.share(), Some(1.0));
    }

    #[test]
    fn a_failure_carries_its_message_only_while_on() {
        let failed =
            progress(r#"{"phase": "failed", "done": 0, "total": 0, "message": "No network."}"#);
        assert_eq!(
            setup_json(ON, &failed, None),
            json!({"state": "failed", "share": null, "message": "No network.", "cleanup_off": null, "gpu_support": null})
        );
        let off = Facts { on: false, ..ON };
        assert_eq!(
            setup_json(off, &failed, None),
            json!({"state": "off", "share": null, "message": null, "cleanup_off": null, "gpu_support": null})
        );
    }

    #[test]
    fn the_state_follows_memory_then_the_switch_then_the_ready_file() {
        let nothing = InstallProgress::default();
        let installed = Facts { ready: true, ..ON };
        assert_eq!(SetupState::of(ON, &nothing), SetupState::Installing);
        assert_eq!(SetupState::of(installed, &nothing), SetupState::Ready);
        assert_eq!(
            SetupState::of(
                Facts {
                    on: false,
                    ..installed
                },
                &nothing
            ),
            SetupState::Off
        );
        assert_eq!(
            SetupState::of(
                Facts {
                    lacking: Some(Lack::Memory),
                    ..installed
                },
                &nothing
            ),
            SetupState::Unsupported
        );
    }

    #[test]
    fn a_broken_or_unknown_file_is_no_progress() {
        assert_eq!(progress("{\"phase\": \"dow"), InstallProgress::default());
        assert_eq!(
            progress(r#"{"phase": "unpack"}"#),
            InstallProgress::default()
        );
    }

    const WITH_AVX2: &str = "processor\t: 0\nflags\t\t: fpu sse4_2 avx avx2 bmi2\n";
    const WITHOUT_AVX2: &str = "processor\t: 0\nflags\t\t: fpu sse4_2 avx\n";

    #[test]
    fn an_eight_gigabyte_machine_with_avx2_is_enough() {
        let eight_gb_reported = 7_865_432 * 1024;
        let four_gb_reported = 3_874_512 * 1024;
        assert_eq!(Lack::of(eight_gb_reported, WITH_AVX2), None);
        assert_eq!(Lack::of(four_gb_reported, WITH_AVX2), Some(Lack::Memory));
        assert_eq!(
            Lack::of(eight_gb_reported, WITHOUT_AVX2),
            Some(Lack::Processor)
        );
        assert_eq!(Lack::of(eight_gb_reported, ""), Some(Lack::Processor));
    }

    #[test]
    fn unsupported_says_what_is_missing() {
        let old = Facts {
            lacking: Some(Lack::Processor),
            ..ON
        };
        assert_eq!(
            setup_json(old, &InstallProgress::default(), None),
            json!({"state": "unsupported", "share": null, "message": "Dictation needs a newer processor.", "cleanup_off": null, "gpu_support": null})
        );
    }

    #[test]
    fn why_cleanup_is_off_shows_only_once_dictation_is_ready() {
        let why = Some("too slow on this machine (about 17 s a correction)");
        let nothing = InstallProgress::default();
        let ready = Facts { ready: true, ..ON };
        assert_eq!(setup_json(ready, &nothing, why)["cleanup_off"], json!(why));
        assert_eq!(setup_json(ON, &nothing, why)["cleanup_off"], Value::Null);
    }

    #[test]
    fn gpu_support_shows_only_once_dictation_is_ready() {
        let nothing = InstallProgress::default();
        let without_runtime = Facts {
            gpu_runtime: GpuRuntime::Missing,
            ..ON
        };
        let ready = Facts {
            ready: true,
            ..without_runtime
        };
        assert_eq!(
            setup_json(ready, &nothing, None)["gpu_support"],
            json!({"state": "missing", "packages": ["intel-compute-runtime", "ocl-icd"], "share": null})
        );
        assert_eq!(
            setup_json(without_runtime, &nothing, None)["gpu_support"],
            Value::Null
        );
        let with_runtime = Facts { ready: true, ..ON };
        assert_eq!(
            setup_json(with_runtime, &nothing, None)["gpu_support"],
            Value::Null
        );
    }

    #[test]
    fn setting_up_the_gpu_shares_the_download_while_dictation_stays_ready() {
        let downloading = progress(r#"{"phase": "download", "done": 250, "total": 1000}"#);
        let setting_up = Facts {
            ready: true,
            gpu_runtime: GpuRuntime::SettingUp,
            ..ON
        };
        let shown = setup_json(setting_up, &downloading, None);
        assert_eq!(shown["state"], "ready");
        assert_eq!(shown["share"], Value::Null);
        assert_eq!(shown["gpu_support"]["state"], "setting_up");
        assert_eq!(shown["gpu_support"]["share"], 0.25);
        let failed = Facts {
            gpu_runtime: GpuRuntime::Failed,
            ..setting_up
        };
        assert_eq!(
            setup_json(failed, &downloading, None)["gpu_support"],
            json!({"state": "failed", "packages": ["intel-compute-runtime", "ocl-icd"], "share": null})
        );
    }
}
