//! Voice messages of our own, for any service: recorded from the microphone as Opus in
//! Ogg (what WhatsApp and Telegram both play), and how loud the recording is along its
//! length (the bars drawn for it). The recording is ffmpeg's; it ends when told so on its
//! input. Each service sends the file its own way.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use log::warn;

/// A recording nobody ended is ended for them.
pub const LONGEST: Duration = Duration::from_secs(10 * 60);
/// Shorter than this was a slip of the finger.
pub const SHORTEST: Duration = Duration::from_millis(700);

/// The recording under way: the chat it is for and the file it goes to.
pub struct Recording {
    pub chat: String,
    pub file: PathBuf,
    recorder: Child,
    since: Instant,
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.recorder.kill();
        let _ = self.recorder.wait();
    }
}

impl Recording {
    /// Starts recording the default microphone into `file`.
    pub fn start(chat: &str, file: PathBuf) -> Result<Self> {
        let recorder = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "pulse",
                "-i",
                "default",
            ])
            .args([
                "-ac",
                "1",
                "-ar",
                "48000",
                "-c:a",
                "libopus",
                "-b:a",
                "32k",
                "-application",
                "voip",
            ])
            .args(["-t", &LONGEST.as_secs().to_string(), "-y"])
            .arg(&file)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| anyhow!("the recorder (ffmpeg) didn't start: {e}"))?;
        Ok(Recording {
            chat: chat.to_string(),
            file,
            recorder,
            since: Instant::now(),
        })
    }

    /// Ends the recording. To be sent: how long it lasted, its file finished properly.
    /// Dropped (not to be sent, or too short to mean it): None, and the file is gone.
    pub async fn stop(mut self, send: bool) -> Result<Option<Duration>> {
        let lasted = self.since.elapsed();
        if !send || lasted < SHORTEST {
            let file = self.file.clone();
            drop(self);
            let _ = std::fs::remove_file(&file);
            return Ok(None);
        }
        // "q" is how ffmpeg is asked to finish the file properly.
        let finished = tokio::task::spawn_blocking(move || {
            if let Some(mut input) = self.recorder.stdin.take() {
                let _ = input.write_all(b"q");
            }
            self.recorder.wait().map(|status| status.success())
        })
        .await?;
        if !matches!(finished, Ok(true)) {
            warn!("voice: the recorder ended badly ({finished:?})");
        }
        Ok(Some(lasted))
    }
}

/// How loud the recording is along its length: `count` values 0..=100, the loudest 100.
pub fn waveform(file: &Path, count: usize) -> Option<Vec<u8>> {
    let heard = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(file)
        .args(["-f", "s16le", "-ac", "1", "-ar", "8000", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let samples: Vec<i16> = heard
        .stdout
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    Some(bars(&samples, count))
}

/// The samples' loudness (root mean square) in `count` even parts, scaled so the loudest
/// is 100 (all 0 for silence).
pub fn bars(samples: &[i16], count: usize) -> Vec<u8> {
    if samples.is_empty() {
        return vec![0; count];
    }
    let loud: Vec<f32> = (0..count)
        .map(|bar| {
            let (from, to) = (
                bar * samples.len() / count,
                ((bar + 1) * samples.len() / count).max(bar * samples.len() / count + 1),
            );
            let part = &samples[from.min(samples.len() - 1)..to.min(samples.len())];
            let sum: f32 = part.iter().map(|&s| (s as f32 / 32768.0).powi(2)).sum();
            (sum / part.len().max(1) as f32).sqrt()
        })
        .collect();
    let most = loud.iter().copied().fold(0.0_f32, f32::max);
    if most <= f32::EPSILON {
        return vec![0; count];
    }
    loud.iter()
        .map(|level| (level / most * 100.0).round() as u8)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BARS: usize = 64;

    #[test]
    fn draws_bars() {
        assert_eq!(bars(&[], BARS), vec![0; BARS]);
        assert_eq!(bars(&[0; 800], BARS), vec![0; BARS]);
        // quiet, then loud: the bars follow, the loudest at 100
        let mut samples = vec![1000_i16; 4000];
        samples.extend(vec![20000_i16; 4000]);
        let drawn = bars(&samples, BARS);
        assert_eq!(drawn.len(), BARS);
        assert_eq!(drawn[BARS - 1], 100);
        assert!(drawn[0] > 0 && drawn[0] < 10);
        // fewer samples than bars still draws
        assert_eq!(bars(&[5000; 10], BARS).len(), BARS);
    }
}
