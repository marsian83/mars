use std::f32::consts::TAU;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Result, anyhow};
use log::warn;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};

pub(crate) const RATE: u32 = 16_000;
pub(crate) const FRAME: usize = 960;

const STREAM_NAME: &str = "WhatsApp call";
const SPEAKER_AHEAD: Duration = Duration::from_millis(60);
const SPEAKER_STEP: Duration = Duration::from_millis(20);
const RING_PERIOD_S: f32 = 3.0;

fn pw_record(target: Option<&str>) -> Command {
    let mut command = Command::new("pw-record");
    command.args([
        "--raw",
        "--rate",
        &RATE.to_string(),
        "--channels",
        "1",
        "--format",
        "s16",
    ]);
    command.args(["--latency", "20ms"]);
    command.args([
        "-P",
        &format!("{{ media.role = \"Communication\" application.name = \"{STREAM_NAME}\" }}"),
    ]);
    if let Some(target) = target {
        command.args(["--target", target]);
    }
    command.arg("-").kill_on_drop(true).stderr(Stdio::null());
    command
}

fn pacat(target: Option<&str>) -> Command {
    let mut command = Command::new("pacat");
    command.args(["--playback", "--raw", "--channels=1", "--format=s16le"]);
    command.arg(format!("--rate={RATE}"));
    command.arg(format!("--latency-msec={}", SPEAKER_AHEAD.as_millis()));
    command.arg(format!("--client-name={STREAM_NAME}"));
    command.arg(format!("--stream-name={STREAM_NAME}"));
    command.arg("--property=media.role=Communication");
    if let Some(target) = target {
        command.arg(format!("--device={target}"));
    }
    command.kill_on_drop(true).stderr(Stdio::null());
    command
}

const REOPEN_FIRST: Duration = Duration::from_millis(200);
const REOPEN_AT_MOST: Duration = Duration::from_secs(2);
const SETTLED: Duration = Duration::from_secs(10);
const REOPENS_LOGGED: u32 = 5;

pub(crate) fn microphone(target: Option<&str>) -> Result<async_channel::Receiver<Vec<i16>>> {
    let target = target.map(str::to_string);
    recording(move || {
        pw_record(target.as_deref())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
    })
}

fn recording(
    mut open: impl FnMut() -> std::io::Result<Child> + Send + 'static,
) -> Result<async_channel::Receiver<Vec<i16>>> {
    let mut child = open().map_err(|e| anyhow!("microphone: {e}"))?;
    let (frames, out) = async_channel::bounded::<Vec<i16>>(3);
    tokio::spawn(async move {
        let mut bytes = vec![0u8; FRAME * 2];
        let (mut count, mut peak) = (0u64, 0u16);
        let mut reopen = Reopen::default();
        'streams: while !frames.is_closed() {
            let Some(mut stdout) = child.stdout.take() else {
                break;
            };
            while !frames.is_closed() {
                if let Err(e) = stdout.read_exact(&mut bytes).await {
                    child.start_kill().ok();
                    let Some(opened) = microphone_again(&mut open, &mut reopen, &frames, &e).await
                    else {
                        break 'streams;
                    };
                    child = opened;
                    continue 'streams;
                }
                let frame: Vec<i16> = bytes
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                count += 1;
                peak = peak.max(frame.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0));
                frames.try_send(frame).ok();
            }
        }
        log::info!("microphone: {count} frames, loudest {peak}");
    });
    Ok(out)
}

async fn microphone_again(
    open: &mut impl FnMut() -> std::io::Result<Child>,
    reopen: &mut Reopen,
    frames: &async_channel::Sender<Vec<i16>>,
    why: &std::io::Error,
) -> Option<Child> {
    loop {
        reopen.wait("microphone", why).await;
        if frames.is_closed() {
            return None;
        }
        match open() {
            Ok(child) => return Some(child),
            Err(e) => warn!("microphone: {e}"),
        }
    }
}

pub(crate) fn speaker(target: Option<&str>) -> Result<async_channel::Sender<Vec<i16>>> {
    let target = target.map(str::to_string);
    playing(move || {
        pacat(target.as_deref())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
    })
}

fn playing(
    mut open: impl FnMut() -> std::io::Result<Child> + Send + 'static,
) -> Result<async_channel::Sender<Vec<i16>>> {
    let mut child = open().map_err(|e| anyhow!("speakers: {e}"))?;
    let (frames, incoming) = async_channel::bounded::<Vec<i16>>(64);
    tokio::spawn(async move {
        let mut stdin = child.stdin.take();
        let mut bytes = Vec::with_capacity(FRAME * 2);
        let (mut count, mut peak) = (0u64, 0u16);
        let mut reopen = Reopen::default();
        while let Ok(frame) = incoming.recv().await {
            count += 1;
            peak = peak.max(frame.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0));
            bytes.clear();
            bytes.extend(frame.iter().flat_map(|s| s.to_le_bytes()));
            let written = match stdin.as_mut() {
                Some(stdin) => stdin.write_all(&bytes).await,
                None => Err(std::io::ErrorKind::BrokenPipe.into()),
            };
            if let Err(e) = written {
                child.start_kill().ok();
                reopen.wait("speakers", &e).await;
                if incoming.is_closed() {
                    break;
                }
                while incoming.try_recv().is_ok() {}
                match open() {
                    Ok(opened) => {
                        child = opened;
                        stdin = child.stdin.take();
                    }
                    Err(e) => {
                        warn!("speakers: {e}");
                        stdin = None;
                    }
                }
            }
        }
        log::info!("speakers: {count} frames, loudest {peak}");
    });
    Ok(frames)
}

struct Reopen {
    pause: Duration,
    opened: std::time::Instant,
    times: u32,
}

impl Default for Reopen {
    fn default() -> Self {
        Reopen {
            pause: REOPEN_FIRST,
            opened: std::time::Instant::now(),
            times: 0,
        }
    }
}

impl Reopen {
    async fn wait(&mut self, what: &str, why: &std::io::Error) {
        if self.opened.elapsed() >= SETTLED {
            self.pause = REOPEN_FIRST;
        }
        self.times += 1;
        if self.times <= REOPENS_LOGGED {
            warn!("{what}: {why}: opened again in {:?}", self.pause);
        }
        tokio::time::sleep(self.pause).await;
        self.pause = (self.pause * 2).min(REOPEN_AT_MOST);
        self.opened = std::time::Instant::now();
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the level is scaled to stay well inside the 16-bit range"
)]
fn ring_frames() -> Vec<Vec<i16>> {
    const NOTES: [(f32, f32, f32); 2] = [(0.0, 0.42, 784.0), (0.5, 0.55, 987.8)];
    let mut samples = silent_period();
    for (start, length, hz) in NOTES {
        let (first, count) = (sample_count(start), sample_count(length));
        for i in 0..count {
            let t = i as f32 / RATE as f32;
            let envelope = (t / 0.012).min(1.0) * (-4.5 * t / length).exp();
            let tone = (TAU * hz * t).sin() + 0.35 * (TAU * hz * 2.0 * t).sin();
            samples[first + i] = (tone * envelope * 5200.0) as i16;
        }
    }
    whole_frames(&samples)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the level is scaled to stay well inside the 16-bit range"
)]
fn ringback_frames() -> Vec<Vec<i16>> {
    const BUZZES: [(f32, f32); 2] = [(0.0, 0.4), (0.6, 0.4)];
    const EDGE_S: f32 = 0.01;
    let mut samples = silent_period();
    for (start, length) in BUZZES {
        let (first, count) = (sample_count(start), sample_count(length));
        for i in 0..count {
            let t = i as f32 / RATE as f32;
            let envelope = (t / EDGE_S).min((length - t) / EDGE_S).clamp(0.0, 1.0);
            let tone = 0.5 * ((TAU * 400.0 * t).sin() + (TAU * 450.0 * t).sin());
            samples[first + i] = (tone * envelope * 3500.0) as i16;
        }
    }
    whole_frames(&samples)
}

fn silent_period() -> Vec<i16> {
    vec![0i16; sample_count(RING_PERIOD_S) / FRAME * FRAME]
}

fn whole_frames(samples: &[i16]) -> Vec<Vec<i16>> {
    samples.chunks(FRAME).map(<[i16]>::to_vec).collect()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a span of a few seconds is a few tens of thousands of samples"
)]
fn sample_count(seconds: f32) -> usize {
    (seconds * RATE as f32) as usize
}

pub(crate) struct Ring(Arc<AtomicBool>);

impl Drop for Ring {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn ring() -> Result<Ring> {
    looped(&ring_frames(), None)
}

pub(crate) fn ringback(target: Option<&str>) -> Result<Ring> {
    looped(&ringback_frames(), target)
}

fn speaker_step_samples() -> usize {
    usize::try_from(u128::from(RATE) * SPEAKER_STEP.as_millis() / 1000)
        .expect("a speaker step is a few hundred samples")
}

fn looped(frames: &[Vec<i16>], target: Option<&str>) -> Result<Ring> {
    let out = speaker(target)?;
    let frames: Vec<Vec<i16>> = frames
        .concat()
        .chunks(speaker_step_samples())
        .map(<[i16]>::to_vec)
        .collect();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    tokio::spawn(async move {
        let mut every = tokio::time::interval(SPEAKER_STEP);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        'ringing: loop {
            for frame in &frames {
                every.tick().await;
                if stopped.load(Ordering::Relaxed) || out.send(frame.clone()).await.is_err() {
                    break 'ringing;
                }
            }
        }
    });
    Ok(Ring(stop))
}

pub(crate) struct EchoCancel {
    module: String,
    pub speaker: String,
    pub microphone: String,
}

fn canceller_names(account: &str) -> (String, String) {
    (
        format!("mars_call_out_{account}"),
        format!("mars_call_mic_{account}"),
    )
}

impl EchoCancel {
    pub(crate) fn start(account: &str) -> Option<EchoCancel> {
        clear_left_behind(account);
        if std::env::var("MARS_INBOX_ECHO_CANCEL").is_ok_and(|v| v == "off") {
            return None;
        }
        let sink = pactl(&["get-default-sink"])?;
        let source = pactl(&["get-default-source"])?;
        if sink.is_empty() || source.is_empty() {
            return None;
        }
        let (speaker, microphone) = canceller_names(account);
        let module = pactl(&[
            "load-module",
            "module-echo-cancel",
            "aec_method=webrtc",
            &format!("source_name={microphone}"),
            &format!("sink_name={speaker}"),
            &format!("source_master={source}"),
            &format!("sink_master={sink}"),
        ])?;
        log::info!("echo cancelling on ({source} / {sink})");
        Some(EchoCancel {
            module,
            speaker,
            microphone,
        })
    }
}

impl Drop for EchoCancel {
    fn drop(&mut self) {
        pactl(&["unload-module", &self.module]);
        log::info!("echo cancelling off");
    }
}

fn pactl(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("pactl")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub(crate) fn clear_left_behind(account: &str) {
    let Some(modules) = pactl(&["list", "short", "modules"]) else {
        return;
    };
    let ours = format!("sink_name={}", canceller_names(account).0);
    for line in modules
        .lines()
        .filter(|l| l.contains("module-echo-cancel") && l.split_whitespace().any(|arg| arg == ours))
    {
        if let Some(id) = line.split_whitespace().next() {
            pactl(&["unload-module", id]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_is_whole_frames_and_not_loud() {
        let frames = ring_frames();
        assert_eq!(frames.len(), 50);
        assert!(frames.iter().all(|frame| frame.len() == FRAME));
        let peak = frames
            .iter()
            .flatten()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap();
        assert!(peak > 2000 && peak < 9000, "peak {peak}");
        assert!(frames.last().unwrap().iter().all(|&s| s == 0));
    }

    #[test]
    fn the_ringback_is_two_buzzes_then_quiet() {
        let frames = ringback_frames();
        assert_eq!(frames.len(), 50);
        assert!(frames.iter().all(|frame| frame.len() == FRAME));
        let peak = frames
            .iter()
            .flatten()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap();
        assert!(peak > 2000 && peak < 5000, "peak {peak}");
        let sounding: Vec<bool> = frames
            .iter()
            .map(|frame| frame.iter().any(|&s| s != 0))
            .collect();
        let starts = sounding
            .windows(2)
            .filter(|pair| !pair[0] && pair[1])
            .count()
            + usize::from(sounding[0]);
        assert_eq!(starts, 2);
        assert!(!sounding.last().unwrap());
    }

    fn sh(script: &str, stdin: Stdio, stdout: Stdio) -> std::io::Result<Child> {
        Command::new("sh")
            .args(["-c", script])
            .stdin(stdin)
            .stdout(stdout)
            .kill_on_drop(true)
            .spawn()
    }

    #[tokio::test]
    async fn a_microphone_that_ends_is_opened_again() {
        let opened = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&opened);
        let frames = recording(move || {
            counted.fetch_add(1, Ordering::Relaxed);
            sh(
                &format!("head -c {} /dev/zero", FRAME * 4),
                Stdio::null(),
                Stdio::piped(),
            )
        })
        .unwrap();
        for _ in 0..7 {
            let frame = tokio::time::timeout(Duration::from_secs(3), frames.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(frame.len(), FRAME);
        }
        assert!(opened.load(Ordering::Relaxed) >= 4);
    }

    #[tokio::test]
    async fn speakers_that_end_are_opened_again() {
        let opened = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&opened);
        let frames = playing(move || {
            counted.fetch_add(1, Ordering::Relaxed);
            sh(
                &format!("head -c {} >/dev/null", FRAME * 2),
                Stdio::piped(),
                Stdio::null(),
            )
        })
        .unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while opened.load(Ordering::Relaxed) < 3 && std::time::Instant::now() < until {
            frames.try_send(vec![0; FRAME]).ok();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(opened.load(Ordering::Relaxed) >= 3);
    }
}
