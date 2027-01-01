use std::io;
use std::process::ExitStatus;
use std::process::Stdio;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::process::Child;
use tokio::process::Command;
use tokio::time;

use super::Interruption;
use super::LockedBytes;
use super::RunError;
use super::Runner;
use super::ToolCall;
use super::ToolOutput;
use super::child_fds::SecretPipes;

const TOOL_PATH: &str = "/usr/bin";

pub struct RealRunner;

struct Collected {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    secret_stdout: Option<LockedBytes>,
}

impl Runner for RealRunner {
    async fn run(&self, call: &ToolCall<'_>) -> Result<ToolOutput, RunError> {
        let spawn_error = |source| RunError::Spawn {
            call: call.to_string(),
            source,
        };
        let pipes = SecretPipes::filled(&call.secrets).map_err(spawn_error)?;
        let mut command = Command::new(call.program);
        command
            .args(&call.args)
            .env_clear()
            .env("PATH", TOOL_PATH)
            .env("LC_ALL", "C")
            .stdin(if call.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(call.interruption == Interruption::OnTimeoutOrDrop);
        pipes.hand_to(&mut command);
        let mut child = command.spawn().map_err(spawn_error)?;
        drop(pipes);
        let collected = match call.interruption {
            Interruption::OnTimeoutOrDrop => time::timeout(call.timeout, collect(&mut child, call))
                .await
                .map_err(|_| RunError::TimedOut {
                    call: call.to_string(),
                    timeout: call.timeout,
                })?,
            Interruption::Never => collect(&mut child, call).await,
        }
        .map_err(spawn_error)?;
        let exit_code = collected.status.code().ok_or_else(|| RunError::Signalled {
            call: call.to_string(),
        })?;
        Ok(ToolOutput {
            exit_code,
            stdout: collected.stdout,
            stderr: collected.stderr,
            secret_stdout: collected.secret_stdout,
        })
    }
}

async fn collect(child: &mut Child, call: &ToolCall<'_>) -> io::Result<Collected> {
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), call.input.as_ref()) {
        match stdin.write_all(input.as_bytes()).await {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {}
            written => written?,
        }
    }
    let mut stdout = child.stdout.take().expect("stdout is always piped");
    let mut stderr = child.stderr.take().expect("stderr is always piped");
    let read_stdout = async {
        if call.secret_stdout.is_some() {
            Ok::<_, io::Error>((Vec::new(), Some(LockedBytes::read_from(&mut stdout).await?)))
        } else {
            let mut plain = Vec::new();
            stdout.read_to_end(&mut plain).await?;
            Ok::<_, io::Error>((plain, None))
        }
    };
    let read_stderr = async {
        let mut text = Vec::new();
        stderr.read_to_end(&mut text).await?;
        Ok::<_, io::Error>(text)
    };
    let (status, (stdout, secret_stdout), stderr) =
        tokio::try_join!(child.wait(), read_stdout, read_stderr)?;
    Ok(Collected {
        status,
        stdout,
        stderr,
        secret_stdout,
    })
}
