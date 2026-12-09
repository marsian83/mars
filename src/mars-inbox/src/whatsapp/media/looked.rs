use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Default)]
pub(super) struct Looked {
    pub width: u32,
    pub height: u32,
    pub seconds: u32,
    pub preview: Option<Vec<u8>>,
}

pub(super) fn look_at(path: &str) -> Looked {
    let mut looked = Looked::default();
    probe_shape(path, &mut looked);
    looked.preview = first_frame_preview(path);
    looked
}

fn probe_shape(path: &str, looked: &mut Looked) {
    let probed = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args([
            "stream=width,height:stream_side_data=rotation:format=duration",
            "-of",
            "default=nw=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output();
    let Ok(out) = probed else { return };
    let mut turned = false;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        match line.split_once('=') {
            Some(("width", v)) => looked.width = v.parse().unwrap_or(0),
            Some(("height", v)) => looked.height = v.parse().unwrap_or(0),
            Some(("duration", v)) => looked.seconds = rounded_seconds(v),
            Some(("rotation", v)) => turned = matches!(v.trim_start_matches('-'), "90" | "270"),
            _ => {}
        }
    }
    if turned {
        (looked.width, looked.height) = (looked.height, looked.width);
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a probed duration is rounded, and a float cast to u32 saturates"
)]
fn rounded_seconds(text: &str) -> u32 {
    text.parse::<f64>().map_or(0, |s| s.round() as u32)
}

fn first_frame_preview(path: &str) -> Option<Vec<u8>> {
    let preview = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-i",
            path,
            "-frames:v",
            "1",
            "-vf",
            "scale=100:-2",
            "-f",
            "image2",
            "-c:v",
            "mjpeg",
        ])
        .args(["-q:v", "6", "pipe:1"])
        .stdin(Stdio::null())
        .output();
    preview
        .ok()
        .map(|out| out.stdout)
        .filter(|jpeg| jpeg.starts_with(b"\xFF\xD8"))
}

pub(super) async fn make_poster(video: PathBuf, poster: PathBuf) {
    tokio::task::spawn_blocking(move || {
        if let Some(dir) = poster.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Command::new("ffmpeg")
            .args(["-v", "error", "-threads", "1", "-y", "-i"])
            .arg(&video)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale='min(720,iw)':-2",
                "-q:v",
                "4",
            ])
            .arg(&poster)
            .stdin(Stdio::null())
            .status()
    })
    .await
    .ok();
}
