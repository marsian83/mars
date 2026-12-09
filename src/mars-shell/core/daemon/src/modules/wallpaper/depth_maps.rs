use std::future;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;
use tokio::process::Command;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinSet;

use super::child_process::{self, ChildError, Placement};
use super::depth_files::{DepthFacts, DepthFiles};
use super::setting::{current_setting, removed};
use super::state::{Busy, wallpaper_dir};
use crate::module::Ctx;
use crate::modules::depth::{self, ModelState};
use crate::modules::theme::trial::SettingsFiles;

const PROGRAM: &str = "mars-depth";
const SCOPE_PREFIX: &str = "mars-core-depth";

#[derive(Debug, Error)]
enum DepthError {
    #[error("{0}")]
    Child(#[from] ChildError),
    #[error("{0}")]
    File(#[from] io::Error),
    #[error("its facts: {0}")]
    Facts(#[from] serde_json::Error),
}

enum Outcome {
    Made(DepthFacts),
    Failed(DepthError),
    Stopped,
}

struct Ran {
    number: u64,
    original: PathBuf,
    outcome: Outcome,
}

struct Running {
    number: u64,
    original: PathBuf,
    stop: oneshot::Sender<()>,
}

struct Run {
    program: PathBuf,
    original: PathBuf,
    files: DepthFiles,
    parts: DepthFiles,
    model_file: PathBuf,
}

#[must_use]
pub(super) fn may_run(ctx: &Ctx) -> bool {
    ctx.acting().is_ok() && ctx.opts.may_act(depth::MODULE)
}

pub(super) struct DepthMaps {
    program: PathBuf,
    folder: PathBuf,
    model_file: Option<PathBuf>,
    model: Option<ModelState>,
    running: Option<Running>,
    runs_started: u64,
    runs: JoinSet<Ran>,
    failed_for: watch::Sender<Option<PathBuf>>,
}

impl DepthMaps {
    #[must_use]
    pub(super) fn new(model_file: Option<PathBuf>) -> DepthMaps {
        DepthMaps {
            program: PathBuf::from(PROGRAM),
            folder: wallpaper_dir(),
            model_file,
            model: None,
            running: None,
            runs_started: 0,
            runs: JoinSet::new(),
            failed_for: watch::Sender::new(None),
        }
    }

    #[must_use]
    pub(super) fn failed_for(&self) -> watch::Receiver<Option<PathBuf>> {
        self.failed_for.subscribe()
    }

    pub(super) fn model_seen(&mut self, model: Option<ModelState>) {
        self.model = model;
        self.failed_for.send_replace(None);
        if !self.is_on() {
            self.stop_running();
        }
    }

    pub(super) async fn caught_up(&mut self, files: &SettingsFiles, queue: Busy) {
        match current_setting(files).await {
            Ok(setting) => self.caught_up_to(setting.original.as_deref(), queue).await,
            Err(error) => log::warn!("the wallpaper's depth map: {}", error.msg),
        }
    }

    pub(super) async fn next_finished(&mut self) {
        loop {
            let Some(joined) = self.runs.join_next().await else {
                return future::pending().await;
            };
            match joined {
                Ok(ran) => return self.finished(ran),
                Err(error) => log::warn!("a depth map's task: {error}"),
            }
        }
    }

    async fn caught_up_to(&mut self, original: Option<&Path>, queue: Busy) {
        let wanted = original
            .filter(|_| self.is_on())
            .and_then(|original| Some((original, DepthFiles::of(original, &self.folder)?)));
        let Some((original, files)) = wanted else {
            self.stop_running();
            return;
        };
        if self
            .running
            .as_ref()
            .is_some_and(|running| running.original == original)
        {
            return;
        }
        self.stop_running();
        if queue == Busy::Working
            || self.model != Some(ModelState::Ready)
            || self.has_failed(original)
        {
            return;
        }
        let Some(model_file) = self.model_file.clone() else {
            return;
        };
        if is_made(&files, &model_file).await {
            return;
        }
        self.started(original.to_path_buf(), files, model_file);
    }

    fn finished(&mut self, ran: Ran) {
        let current = self
            .running
            .take_if(|running| running.number == ran.number)
            .is_some();
        match ran.outcome {
            Outcome::Made(facts) => log::info!(
                "the depth map of {}: {:?} in {:.2} s, peak resident {}",
                ran.original.display(),
                facts.verdict,
                facts.seconds,
                facts
                    .peak_resident_mib
                    .map_or_else(|| "unknown".to_string(), |mib| format!("{mib} MiB")),
            ),
            Outcome::Failed(error) => {
                log::warn!("the depth map of {}: {error}", ran.original.display());
                if current {
                    self.failed_for.send_replace(Some(ran.original));
                }
            }
            Outcome::Stopped => {}
        }
    }

    fn is_on(&self) -> bool {
        !matches!(self.model, None | Some(ModelState::Off))
    }

    fn has_failed(&self, original: &Path) -> bool {
        self.failed_for.borrow().as_deref() == Some(original)
    }

    fn stop_running(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop.send(()).ok();
        }
    }

    fn started(&mut self, original: PathBuf, files: DepthFiles, model_file: PathBuf) {
        self.runs_started += 1;
        let number = self.runs_started;
        let (stop, stopped) = oneshot::channel();
        let run = Run {
            program: self.program.clone(),
            original: original.clone(),
            parts: files.parts(number),
            files,
            model_file,
        };
        self.runs.spawn(async move {
            let outcome = run
                .outcome(async move {
                    stopped.await.ok();
                })
                .await;
            Ran {
                number,
                original: run.original,
                outcome,
            }
        });
        self.running = Some(Running {
            number,
            original,
            stop,
        });
    }
}

async fn is_made(files: &DepthFiles, model_file: &Path) -> bool {
    let checked = files.clone();
    let expected_model = model_file.to_path_buf();
    let found = tokio::task::spawn_blocking(move || checked.found(&expected_model)).await;
    match found {
        Ok(Ok(made)) => made.is_some(),
        Ok(Err(error)) => {
            log::warn!("{}: {error}, so it is made again", files.facts.display());
            files.removed().await;
            false
        }
        Err(error) => {
            log::warn!(
                "reading {}: {error}, so it is made again",
                files.facts.display()
            );
            false
        }
    }
}

impl Run {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg(&self.original)
            .arg(&self.parts.map)
            .arg(&self.parts.facts)
            .arg("--model")
            .arg(&self.model_file);
        command
    }

    async fn outcome(&self, stop: impl Future<Output = ()>) -> Outcome {
        let facts = match self.placed(stop).await {
            Ok(facts) => facts,
            Err(error) => {
                self.parts.removed().await;
                return self.ended_early(error);
            }
        };
        if self.original_is_kept().await {
            return Outcome::Made(facts);
        }
        self.files.removed().await;
        Outcome::Stopped
    }

    fn ended_early(&self, error: DepthError) -> Outcome {
        match error {
            DepthError::Child(ChildError::Stopped { .. }) => Outcome::Stopped,
            DepthError::Child(killed @ ChildError::Killed { .. }) => {
                log::warn!("the depth map of {}: {killed}", self.original.display());
                Outcome::Stopped
            }
            error => Outcome::Failed(error),
        }
    }

    async fn placed(&self, stop: impl Future<Output = ()>) -> Result<DepthFacts, DepthError> {
        let placement = Placement::InBackground {
            scope_prefix: SCOPE_PREFIX,
        };
        child_process::ran_unless_stopped(self.command(), placement, stop).await?;
        let facts: DepthFacts = serde_json::from_slice(&tokio::fs::read(&self.parts.facts).await?)?;
        tokio::fs::rename(&self.parts.map, &self.files.map).await?;
        if let Err(error) = tokio::fs::rename(&self.parts.facts, &self.files.facts).await {
            removed(&self.files.map).await;
            return Err(error.into());
        }
        Ok(facts)
    }

    async fn original_is_kept(&self) -> bool {
        !matches!(tokio::fs::try_exists(&self.original).await, Ok(false))
    }
}

#[cfg(test)]
mod tests;
