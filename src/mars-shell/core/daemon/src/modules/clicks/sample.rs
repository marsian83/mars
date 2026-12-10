use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

use thiserror::Error;
use tokio::process::Command;

use super::cuts::Cuts;

pub(super) const RATE_HZ: u32 = 48_000;
pub(super) const CHANNELS: usize = 2;
const LONGEST: Duration = Duration::from_secs(1);

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("starting ffmpeg for {}: {source}", path.display())]
    Start { path: PathBuf, source: io::Error },
    #[error("ffmpeg can't read {}: {reason}", path.display())]
    Unreadable { path: PathBuf, reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    modified: SystemTime,
    bytes: u64,
}

async fn stamp_of(path: &Path) -> Option<FileStamp> {
    let metadata = tokio::fs::metadata(path).await.ok()?;
    Some(FileStamp {
        modified: metadata.modified().ok()?,
        bytes: metadata.len(),
    })
}

#[derive(Debug, Clone)]
pub(super) struct Sample {
    path: PathBuf,
    stamp: Option<FileStamp>,
    pub pcm: Arc<[i16]>,
}

impl Sample {
    pub(super) async fn is_decoded_from(&self, path: &Path) -> bool {
        self.path == path && self.stamp.is_some() && stamp_of(path).await == self.stamp
    }

    pub(super) async fn decode(path: &Path) -> Result<Sample, DecodeError> {
        let stamp = stamp_of(path).await;
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args(["-t", &LONGEST.as_secs_f64().to_string()])
            .args(["-f", "s16le", "-ar", &RATE_HZ.to_string()])
            .args(["-ac", &CHANNELS.to_string(), "-"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .map_err(|source| DecodeError::Start {
                path: path.to_path_buf(),
                source,
            })?;
        if !output.status.success() || output.stdout.is_empty() {
            return Err(DecodeError::Unreadable {
                path: path.to_path_buf(),
                reason: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        let pcm: Arc<[i16]> = output
            .stdout
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        Ok(Sample {
            path: path.to_path_buf(),
            stamp,
            pcm,
        })
    }
}

pub(super) async fn decoded_cuts(
    wanted: &Cuts<PathBuf>,
    decoded_before: &[&Sample],
) -> Result<Cuts<Sample>, DecodeError> {
    let mut decoded: HashMap<&Path, Sample> = HashMap::new();
    for (_, path) in wanted.entries() {
        if decoded.contains_key(path.as_path()) {
            continue;
        }
        let sample = match reusable(decoded_before, path).await {
            Some(sample) => sample.clone(),
            None => Sample::decode(path).await?,
        };
        decoded.insert(path, sample);
    }
    Ok(wanted.map(|path| decoded[path.as_path()].clone()))
}

async fn reusable<'before>(
    decoded_before: &[&'before Sample],
    path: &Path,
) -> Option<&'before Sample> {
    for sample in decoded_before {
        if sample.is_decoded_from(path).await {
            return Some(sample);
        }
    }
    None
}
