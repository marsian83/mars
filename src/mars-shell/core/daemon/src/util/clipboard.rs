use std::io;
use std::process::Stdio;
use std::time::Duration;

use thiserror::Error;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const WL_COPY: &str = "wl-copy";
const GIVE_UP_AFTER: Duration = Duration::from_secs(20);

#[derive(Debug, Error)]
pub enum CopyError {
    #[error("{WL_COPY}: {0}")]
    Run(#[from] io::Error),
    #[error("{WL_COPY} failed")]
    Failed,
}

pub async fn copy_text(text: &str) -> Result<(), CopyError> {
    let mut command = Command::new(WL_COPY);
    command.args(["--", text]);
    finish(command, None).await
}

pub async fn copy_secret(text: &str) -> Result<(), CopyError> {
    let mut command = Command::new(WL_COPY);
    command.arg("--sensitive");
    finish(command, Some(text.as_bytes())).await
}

pub async fn copy_bytes(mime: Option<&str>, bytes: &[u8]) -> Result<(), CopyError> {
    let mut command = Command::new(WL_COPY);
    if let Some(mime) = mime {
        command.args(["--type", mime]);
    }
    finish(command, Some(bytes)).await
}

async fn finish(mut command: Command, input: Option<&[u8]>) -> Result<(), CopyError> {
    let mut child = command
        .env_remove("LD_PRELOAD")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(bytes).await?;
    }
    let status = tokio::time::timeout(GIVE_UP_AFTER, child.wait())
        .await
        .map_err(|_| CopyError::Failed)??;
    if status.success() {
        Ok(())
    } else {
        Err(CopyError::Failed)
    }
}
