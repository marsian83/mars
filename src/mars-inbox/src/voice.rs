use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use log::warn;

use crate::media_tool;

pub(crate) const LONGEST: Duration = Duration::from_mins(10);
pub(crate) const SHORTEST: Duration = Duration::from_millis(700);

pub(crate) struct Recording {
    pub chat: String,
    pub file: PathBuf,
    recorder: Child,
    since: Instant,
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.recorder.kill().ok();
        self.recorder.wait().ok();
    }
}

impl Recording {
    pub(crate) fn start(chat: &str, file: PathBuf) -> Result<Self> {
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

    pub(crate) async fn stop(mut self, send: bool) -> Result<Option<Duration>> {
        let lasted = self.since.elapsed().min(LONGEST);
        if !send || lasted < SHORTEST {
            let file = self.file.clone();
            drop(self);
            std::fs::remove_file(&file).ok();
            return Ok(None);
        }
        let finished = tokio::task::spawn_blocking(move || {
            if let Some(mut input) = self.recorder.stdin.take() {
                input.write_all(b"q").ok();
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

pub(crate) fn waveform(file: &Path, count: usize) -> Option<Vec<u8>> {
    let mut decode = media_tool::ffmpeg();
    decode
        .args(["-loglevel", "error", "-i"])
        .arg(file)
        .args(["-f", "s16le", "-ac", "1", "-ar", "8000"]);
    media_tool::output(&mut decode, "-");
    let heard = media_tool::run(decode, None, media_tool::CONVERT_FOR)?;
    let samples: Vec<i16> = heard
        .stdout
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    Some(bars(&samples, count))
}

pub(crate) fn bars(samples: &[i16], count: usize) -> Vec<u8> {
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
            let sum: f32 = part.iter().map(|&s| (f32::from(s) / 32768.0).powi(2)).sum();
            (sum / part.len().max(1) as f32).sqrt()
        })
        .collect();
    let most = loud.iter().copied().fold(0.0_f32, f32::max);
    if most <= f32::EPSILON {
        return vec![0; count];
    }
    loud.iter().map(|level| percent(level / most)).collect()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a share of the loudest is rounded into 0..=100"
)]
fn percent(share: f32) -> u8 {
    (share * 100.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const BARS: usize = 64;

    #[tokio::test]
    async fn a_recording_left_on_lasts_no_longer_than_its_file() {
        let recording = Recording {
            chat: "c".to_string(),
            file: PathBuf::from("/nonexistent/voice.ogg"),
            recorder: Command::new("true").stdin(Stdio::piped()).spawn().unwrap(),
            since: Instant::now()
                .checked_sub(LONGEST + Duration::from_mins(5))
                .unwrap(),
        };
        assert_eq!(recording.stop(true).await.unwrap(), Some(LONGEST));
    }

    #[test]
    fn bars_follow_the_loudness_with_the_loudest_at_100() {
        assert_eq!(bars(&[], BARS), vec![0; BARS]);
        assert_eq!(bars(&[0; 800], BARS), vec![0; BARS]);
        let mut samples = vec![1000_i16; 4000];
        samples.extend(vec![20000_i16; 4000]);
        let drawn = bars(&samples, BARS);
        assert_eq!(drawn.len(), BARS);
        assert_eq!(drawn[BARS - 1], 100);
        assert!(drawn[0] > 0 && drawn[0] < 10);
        assert_eq!(bars(&[5000; 10], BARS).len(), BARS);
    }
}
