use std::io;
use std::process::Stdio;
use std::time::Duration;

use thiserror::Error;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const WL_COPY: &str = "wl-copy";
const TEXT_MIME: &str = "text/plain";
const GIVE_UP_AFTER: Duration = Duration::from_secs(20);

#[derive(Debug, Error)]
pub enum CopyError {
    #[error("{WL_COPY}: {0}")]
    Run(#[from] io::Error),
    #[error("{WL_COPY} failed")]
    Failed,
}

pub async fn copy_text(text: &str) -> Result<(), CopyError> {
    copy_bytes(Some(TEXT_MIME), text.as_bytes()).await
}

pub async fn copy_secret(text: &str) -> Result<(), CopyError> {
    let mut command = Command::new(WL_COPY);
    command.arg("--sensitive");
    finish(command, text.as_bytes()).await
}

pub async fn copy_bytes(mime: Option<&str>, bytes: &[u8]) -> Result<(), CopyError> {
    let mut command = Command::new(WL_COPY);
    if let Some(mime) = mime {
        command.args(["--type", mime]);
    }
    finish(command, bytes).await
}

async fn finish(mut command: Command, input: &[u8]) -> Result<(), CopyError> {
    let mut child = command
        .env_remove("LD_PRELOAD")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let copied = async {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).await?;
        }
        child.wait().await
    };
    let status = tokio::time::timeout(GIVE_UP_AFTER, copied)
        .await
        .map_err(|_| CopyError::Failed)??;
    if status.success() {
        Ok(())
    } else {
        Err(CopyError::Failed)
    }
}
