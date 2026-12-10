use std::future;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Stdio};

use mars_fetch::stop_with_core;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, Command};
use tokio::select;

use crate::util::placed_in_background;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Placement {
    WithCore,
    InBackground { scope_prefix: &'static str },
}

#[derive(Debug, Error)]
pub(super) enum ChildError {
    #[error("{program}: {error}")]
    Unstarted { program: String, error: io::Error },
    #[error("waiting for {program}: {error}")]
    Unwaited { program: String, error: io::Error },
    #[error("{program} ended with {status}")]
    Failed { program: String, status: ExitStatus },
    #[error("{program} was killed ({status})")]
    Killed { program: String, status: ExitStatus },
    #[error("{program} was stopped")]
    Stopped { program: String },
}

struct Ended {
    status: ExitStatus,
    said: Vec<u8>,
}

pub(super) async fn ran(command: Command, placement: Placement) -> Result<(), ChildError> {
    ran_unless_stopped(command, placement, future::pending()).await
}

pub(super) async fn ran_unless_stopped(
    mut command: Command,
    placement: Placement,
    stop: impl Future<Output = ()>,
) -> Result<(), ChildError> {
    let program = command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned();
    let line = command_line(&command);
    stop_with_core(command.as_std_mut());
    let spawned = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return Err(ChildError::Unstarted { program, error }),
    };
    if let Placement::InBackground { scope_prefix } = placement
        && let Some(pid) = child.id()
        && !cfg!(test)
    {
        placed_in_background(scope_prefix, pid).await;
    }
    let stderr = child.stderr.take().expect("the child's stderr is piped");
    let waited = select! {
        ended = ended(&mut child, stderr) => Some(ended),
        () = stop => None,
    };
    let Some(ended) = waited else {
        return match child.kill().await {
            Ok(()) => Err(ChildError::Stopped { program }),
            Err(error) => Err(ChildError::Unwaited { program, error }),
        };
    };
    let ended = match ended {
        Ok(ended) => ended,
        Err(error) => return Err(ChildError::Unwaited { program, error }),
    };
    if ended.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&ended.said);
    log::warn!("{line}: {}", said.trim());
    let status = ended.status;
    if status.signal().is_some() {
        return Err(ChildError::Killed { program, status });
    }
    Err(ChildError::Failed { program, status })
}

async fn ended(child: &mut Child, mut stderr: ChildStderr) -> io::Result<Ended> {
    let mut said = Vec::new();
    let (status, read) = tokio::join!(child.wait(), stderr.read_to_end(&mut said));
    read?;
    Ok(Ended {
        status: status?,
        said,
    })
}

fn command_line(command: &Command) -> String {
    let command = command.as_std();
    let words: Vec<String> = [command.get_program()]
        .into_iter()
        .chain(command.get_args())
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    words.join(" ")
}
