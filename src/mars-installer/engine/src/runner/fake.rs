use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::PoisonError;

use super::ChildFd;
use super::Effect;
use super::Interruption;
use super::LockedBytes;
use super::RunError;
use super::Runner;
use super::SecretKind;
use super::ToolCall;
use super::ToolOutput;

type ToolEffect = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct FakeRunner {
    replies: Mutex<HashMap<String, VecDeque<Scripted>>>,
    effects: HashMap<String, ToolEffect>,
    rescripts: HashMap<String, Vec<(String, Scripted)>>,
    log: Mutex<Vec<RecordedCall>>,
}

#[derive(Debug, Clone)]
enum Scripted {
    Output {
        exit_code: i32,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCall {
    pub command_line: String,
    pub effect: Effect,
    pub interruption: Interruption,
    pub input: Option<String>,
    pub secrets: Vec<(ChildFd, SecretKind)>,
    pub secret_stdout: Option<SecretKind>,
}

impl FakeRunner {
    pub fn reply(&mut self, script_key: &str, exit_code: i32, stdout: &str) {
        self.replace(script_key, Scripted::output(exit_code, stdout, ""));
    }

    pub fn complain(&mut self, script_key: &str, exit_code: i32, stderr: &str) {
        self.replace(script_key, Scripted::output(exit_code, "", stderr));
    }

    pub fn reply_then(&mut self, script_key: &str, exit_code: i32, stdout: &str) {
        self.replies_mut()
            .entry(script_key.to_owned())
            .or_default()
            .push_back(Scripted::output(exit_code, stdout, ""));
    }

    pub fn when_run(&mut self, script_key: &str, effect: ToolEffect) {
        self.effects.insert(script_key.to_owned(), effect);
    }

    pub fn reply_after(
        &mut self,
        trigger_key: &str,
        script_key: &str,
        exit_code: i32,
        stdout: &str,
    ) {
        self.rescripts
            .entry(trigger_key.to_owned())
            .or_default()
            .push((
                script_key.to_owned(),
                Scripted::output(exit_code, stdout, ""),
            ));
    }

    pub fn time_out(&mut self, script_key: &str) {
        self.replace(script_key, Scripted::TimedOut);
    }

    #[must_use]
    pub fn calls(&self) -> Vec<RecordedCall> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[must_use]
    pub fn command_lines(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .map(|call| call.command_line)
            .collect()
    }

    fn replace(&mut self, script_key: &str, scripted: Scripted) {
        self.replies_mut()
            .insert(script_key.to_owned(), VecDeque::from([scripted]));
    }

    fn replies_mut(&mut self) -> &mut HashMap<String, VecDeque<Scripted>> {
        self.replies
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn rescript_after(&self, trigger_key: &str) {
        let Some(rescripts) = self.rescripts.get(trigger_key) else {
            return;
        };
        let mut replies = self.replies.lock().unwrap_or_else(PoisonError::into_inner);
        for (script_key, scripted) in rescripts {
            replies.insert(script_key.clone(), VecDeque::from([scripted.clone()]));
        }
    }

    fn next_reply(&self, script_key: &str) -> Option<Scripted> {
        let mut replies = self.replies.lock().unwrap_or_else(PoisonError::into_inner);
        let queue = replies.get_mut(script_key)?;
        if queue.len() > 1 {
            queue.pop_front()
        } else {
            queue.front().cloned()
        }
    }
}

impl Scripted {
    fn output(exit_code: i32, stdout: &str, stderr: &str) -> Self {
        Self::Output {
            exit_code,
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }
}

impl Runner for FakeRunner {
    async fn run(&self, call: &ToolCall<'_>) -> Result<ToolOutput, RunError> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(RecordedCall {
                command_line: call.to_string(),
                effect: call.effect,
                interruption: call.interruption,
                input: call.input.clone(),
                secrets: call
                    .secrets
                    .iter()
                    .map(|secret| (secret.fd, secret.kind))
                    .collect(),
                secret_stdout: call.secret_stdout,
            });
        let script_key = call.script_key();
        let Some(scripted) = self.next_reply(&script_key) else {
            return Err(RunError::NotScripted { call: script_key });
        };
        let (exit_code, stdout, stderr) = match scripted {
            Scripted::Output {
                exit_code,
                stdout,
                stderr,
            } => {
                if let Some(effect) = self.effects.get(&script_key) {
                    effect();
                }
                self.rescript_after(&script_key);
                (exit_code, stdout, stderr)
            }
            Scripted::TimedOut => {
                return Err(RunError::TimedOut {
                    call: call.to_string(),
                    timeout: call.timeout,
                });
            }
        };
        let (stdout, secret_stdout) = if call.secret_stdout.is_some() {
            let locked = LockedBytes::copy_of(&stdout).map_err(|source| RunError::Spawn {
                call: call.to_string(),
                source,
            })?;
            (Vec::new(), Some(locked))
        } else {
            (stdout, None)
        };
        Ok(ToolOutput {
            exit_code,
            stdout,
            stderr,
            secret_stdout,
        })
    }
}
