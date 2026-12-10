use std::sync::Mutex;
use std::sync::PoisonError;

use super::Effect;
use super::RunError;
use super::Runner;
use super::ToolCall;
use super::ToolOutput;

pub struct DryRunner<R: Runner> {
    reads_through: R,
    transcript: Mutex<Vec<String>>,
}

impl<R: Runner> DryRunner<R> {
    pub fn new(reads_through: R) -> Self {
        Self {
            reads_through,
            transcript: Mutex::new(Vec::new()),
        }
    }

    #[must_use]
    pub fn transcript(&self) -> Vec<String> {
        self.transcript
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl<R: Runner + Sync> Runner for DryRunner<R> {
    async fn run(&self, call: &ToolCall<'_>) -> Result<ToolOutput, RunError> {
        self.transcript
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call.script_key());
        match call.effect {
            Effect::Reads => self.reads_through.run(call).await,
            Effect::Writes => Err(RunError::DryRun {
                call: call.to_string(),
            }),
        }
    }
}
