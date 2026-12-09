//! The microphone and the speakers, as a call wants them: 16 kHz mono, over channels (the
//! microphone in 60 ms frames; the speakers take what the call gives, 20 ms at a time). Each
//! is a PipeWire stream of its own (pw-record, pacat: PipeWire converts the rate and the
//! channels), open only while its channel lives, so no device is held between calls. The
//! speakers go through pacat, not pw-play: pw-play waits on its input when a frame is a
//! moment late and has nothing held to cover it (a hole in the sound each time), where
//! PipeWire's Pulse server holds SPEAKER_AHEAD_MS of the stream and fills it again by
//! itself after it has run dry. While a call lasts, EchoCancel puts PipeWire's echo
//! canceller between it and the devices, so the other side doesn't hear themselves back
//! from the laptop's speakers; the call's streams are aimed at it as they open (one moved
//! there after it opened would be taken back by whatever moves new streams, such as an
//! equaliser).

use std::f32::consts::TAU;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Result, anyhow};
use log::warn;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};

pub const RATE: u32 = 16_000;
/// 60 ms.
pub const FRAME: usize = 960;

/// Named for what it is wherever streams are listed.
const STREAM_NAME: &str = "WhatsApp call";
/// What the speakers' stream holds ahead of what is playing.
const SPEAKER_AHEAD_MS: u32 = 60;
/// The speakers are fed this much at a time (the call's own step, and so the ring's: a
/// bigger step would use up all the stream holds ahead between two of them).
const SPEAKER_STEP_MS: u64 = 20;

/// The microphone's stream: pw-record, raw on stdout, from `target` (a source's name) or
/// wherever PipeWire puts new streams.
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
    // (a call's role: others may duck)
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

/// The speakers' stream: pacat, raw on stdin, to `target` (a sink's name) or wherever
/// PipeWire puts new streams.
fn pacat(target: Option<&str>) -> Command {
    let mut command = Command::new("pacat");
    command.args(["--playback", "--raw", "--channels=1", "--format=s16le"]);
    command.arg(format!("--rate={RATE}"));
    command.arg(format!("--latency-msec={SPEAKER_AHEAD_MS}"));
    command.arg(format!("--client-name={STREAM_NAME}"));
    command.arg(format!("--stream-name={STREAM_NAME}"));
    command.arg("--property=media.role=Communication");
    if let Some(target) = target {
        command.arg(format!("--device={target}"));
    }
    command.kill_on_drop(true).stderr(Stdio::null());
    command
}

/// A stream that ended while its channel lives is opened again after this, doubling up to
/// REOPEN_AT_MOST while it keeps ending: PipeWire's session manager restarting ends
/// pw-record and pacat, and the call would go on deaf and mute.
const REOPEN_FIRST: Duration = Duration::from_millis(200);
const REOPEN_AT_MOST: Duration = Duration::from_secs(2);
/// A stream that lasted this long had settled: its next end starts from REOPEN_FIRST.
const SETTLED: Duration = Duration::from_secs(10);
/// Reopenings logged per stream (one that can't stay open would fill the log).
const REOPENS_LOGGED: u32 = 5;

/// Opens the microphone (`target`: a source's name, else the default): frames of it arrive
/// on the channel until the receiver is dropped.
pub fn microphone(target: Option<&str>) -> Result<async_channel::Receiver<Vec<i16>>> {
    let target = target.map(str::to_string);
    recording(move || {
        pw_record(target.as_deref())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
    })
}

/// Frames read from what `open` starts (raw 16-bit samples on its stdout), opened again
/// whenever it ends, until the receiver is dropped.
fn recording(
    open: impl Fn() -> std::io::Result<Child> + Send + 'static,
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
                    let _ = child.start_kill();
                    child = loop {
                        reopen.wait("microphone", &e).await;
                        if frames.is_closed() {
                            break 'streams;
                        }
                        match open() {
                            Ok(child) => break child,
                            Err(e) => warn!("microphone: {e}"),
                        }
                    };
                    continue 'streams;
                }
                let frame: Vec<i16> = bytes
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                count += 1;
                peak = peak.max(frame.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0));
                // A full channel means the call can't keep up: this frame is lost, not queued.
                let _ = frames.try_send(frame);
            }
        }
        log::info!("microphone: {count} frames, loudest {peak}");
    });
    Ok(out)
}

/// Opens the speakers (`target`: a sink's name, else the default): frames sent on the
/// channel play until the sender is dropped.
pub fn speaker(target: Option<&str>) -> Result<async_channel::Sender<Vec<i16>>> {
    let target = target.map(str::to_string);
    playing(move || {
        pacat(target.as_deref())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
    })
}

/// Frames sent on the channel written to what `open` starts (on its stdin), opened again
/// whenever it ends, until the sender is dropped.
fn playing(
    open: impl Fn() -> std::io::Result<Child> + Send + 'static,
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
                let _ = child.start_kill();
                // (the frames that come meanwhile are dropped: a gap, not a delay)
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

/// When a stream that ended is opened again (see REOPEN_FIRST).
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
    /// Waits before the next opening.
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

/// One period of the ring, as frames: two soft notes, then quiet.
fn ring_frames() -> Vec<Vec<i16>> {
    const PERIOD_S: f32 = 3.0;
    const NOTES: [(f32, f32, f32); 2] = [(0.0, 0.42, 784.0), (0.5, 0.55, 987.8)]; // (start, length, Hz)
    let total = (PERIOD_S * RATE as f32) as usize / FRAME * FRAME;
    let mut samples = vec![0i16; total];
    for (start, length, hz) in NOTES {
        let (first, count) = (
            (start * RATE as f32) as usize,
            (length * RATE as f32) as usize,
        );
        for i in 0..count {
            let t = i as f32 / RATE as f32;
            // A quick rise and a long fall: a struck note, not a beep.
            let envelope = (t / 0.012).min(1.0) * (-4.5 * t / length).exp();
            let tone = (TAU * hz * t).sin() + 0.35 * (TAU * hz * 2.0 * t).sin();
            samples[first + i] = (tone * envelope * 5200.0) as i16;
        }
    }
    samples.chunks(FRAME).map(<[i16]>::to_vec).collect()
}

/// One period of the ringback the caller hears while the other side rings, as frames: two
/// short buzzes of 400 and 450 Hz together, then quiet.
fn ringback_frames() -> Vec<Vec<i16>> {
    const PERIOD_S: f32 = 3.0;
    const BUZZES: [(f32, f32); 2] = [(0.0, 0.4), (0.6, 0.4)]; // (start, length)
    const EDGE_S: f32 = 0.01;
    let total = (PERIOD_S * RATE as f32) as usize / FRAME * FRAME;
    let mut samples = vec![0i16; total];
    for (start, length) in BUZZES {
        let (first, count) = (
            (start * RATE as f32) as usize,
            (length * RATE as f32) as usize,
        );
        for i in 0..count {
            let t = i as f32 / RATE as f32;
            let envelope = (t / EDGE_S).min((length - t) / EDGE_S).clamp(0.0, 1.0);
            let tone = 0.5 * ((TAU * 400.0 * t).sin() + (TAU * 450.0 * t).sin());
            samples[first + i] = (tone * envelope * 3500.0) as i16;
        }
    }
    samples.chunks(FRAME).map(<[i16]>::to_vec).collect()
}

/// Plays over and over until the returned guard is dropped.
pub struct Ring(Arc<AtomicBool>);

impl Drop for Ring {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// An incoming call's ring, on the speakers.
pub fn ring() -> Result<Ring> {
    looped(ring_frames(), None)
}

/// An outgoing call's ringback, on `target` (the call's own speaker).
pub fn ringback(target: Option<&str>) -> Result<Ring> {
    looped(ringback_frames(), target)
}

fn looped(frames: Vec<Vec<i16>>, target: Option<&str>) -> Result<Ring> {
    let out = speaker(target)?;
    let step = RATE as usize * SPEAKER_STEP_MS as usize / 1000;
    let frames: Vec<Vec<i16>> = frames.concat().chunks(step).map(<[i16]>::to_vec).collect();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_millis(SPEAKER_STEP_MS));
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

/// PipeWire's echo canceller (WebRTC's), for as long as this lives: a microphone
/// (`microphone`) and a speaker (`speaker`) of its own in front of the session's, for the
/// call's streams to open on, named for the account (one account's call never takes
/// another's). The session's defaults are never changed: whatever follows them (an
/// equaliser such as EasyEffects) would follow them into the canceller and around in a
/// loop, leaving the real speaker and microphone out. Dropped, it goes. One a crash left
/// behind is cleared by the next (and at start). MARS_INBOX_ECHO_CANCEL=off: never.
pub struct EchoCancel {
    module: String,
    pub speaker: String,
    pub microphone: String,
}

/// The canceller's (speaker, microphone) for one account.
fn canceller_names(account: &str) -> (String, String) {
    (
        format!("mars_call_out_{account}"),
        format!("mars_call_mic_{account}"),
    )
}

impl EchoCancel {
    pub fn start(account: &str) -> Option<EchoCancel> {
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

/// The account's echo canceller a crash left loaded: gone.
pub fn clear_left_behind(account: &str) {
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
        // it ends in quiet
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
        let counted = opened.clone();
        // each one gives two frames, then ends (as PipeWire's session manager restarting does)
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
        let counted = opened.clone();
        // each one takes a frame, then ends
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
            let _ = frames.try_send(vec![0; FRAME]);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(opened.load(Ordering::Relaxed) >= 3);
    }
}
