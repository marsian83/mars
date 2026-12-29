use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::time::SystemTime;

use tokio::process::Command;

use super::child;
use super::child::Finished;
use super::items::FileKind;
use super::items::Item;

use crate::util::xdg;

const THUMBNAIL_WIDTH: u32 = 320;
const THUMBNAIL_HEIGHT: u32 = 140;
const VIDEO_FRAME_AT_SECONDS: &str = "0.5";
const GDK_PIXBUF_SVG_DPI: &str = "90";
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Size {
    pub width: u32,
    pub height: u32,
}

#[must_use]
fn cache_dir() -> PathBuf {
    xdg::cache().join("mars/clipthumbs")
}

fn fit_filter() -> String {
    let scale = format!("min(min({THUMBNAIL_WIDTH}/iw\\,{THUMBNAIL_HEIGHT}/ih)\\,1)");
    format!("scale=w='max(1\\,trunc(iw*{scale}))':h='max(1\\,trunc(ih*{scale}))'")
}

fn ffmpeg_frame(input: &str, at_seconds: Option<&str>, filter: &str) -> Command {
    let mut ffmpeg = child::command("ffmpeg");
    ffmpeg.args(["-v", "error"]);
    if let Some(at_seconds) = at_seconds {
        ffmpeg.args(["-ss", at_seconds]);
    }
    ffmpeg.args(["-i", input, "-frames:v", "1", "-vf", filter]);
    ffmpeg.args(["-f", "image2pipe", "-vcodec", "png", "-"]);
    ffmpeg
}

async fn copied_image(item: &Item) -> Option<Finished> {
    let mut cliphist = child::command("cliphist");
    cliphist.args(["decode", &item.id]);
    let decoded = child::run(cliphist).await.ok()?;
    if !decoded.succeeded || decoded.stdout.is_empty() {
        return None;
    }
    let ffmpeg = ffmpeg_frame("pipe:0", None, &fit_filter());
    child::run_with_input(ffmpeg, Some(decoded.stdout))
        .await
        .ok()
}

async fn copied_file(path: &str, kind: FileKind) -> Option<Finished> {
    match kind {
        FileKind::Image if is_svg(path) => svg(path).await,
        FileKind::Image => child::run(ffmpeg_frame(path, None, &fit_filter()))
            .await
            .ok(),
        FileKind::Video => {
            let filter = format!("scale={THUMBNAIL_WIDTH}:-2,{}", fit_filter());
            let ffmpeg = ffmpeg_frame(path, Some(VIDEO_FRAME_AT_SECONDS), &filter);
            child::run(ffmpeg).await.ok()
        }
        FileKind::Folder | FileKind::Audio | FileKind::Pdf | FileKind::File => None,
    }
}

async fn png_of(item: &Item) -> Option<Vec<u8>> {
    let made = if item.image().is_some() {
        copied_image(item).await?
    } else {
        let [file] = item.files() else {
            return None;
        };
        if !is_file(Path::new(&file.path)).await {
            return None;
        }
        copied_file(&file.path, file.kind).await?
    };
    (made.succeeded && !made.stdout.is_empty()).then_some(made.stdout)
}

fn is_svg(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

#[must_use]
pub(super) fn png_size(png: &[u8]) -> Option<Size> {
    if png.len() < 24 || &png[..8] != PNG_SIGNATURE {
        return None;
    }
    Some(Size {
        width: u32::from_be_bytes(png[16..20].try_into().ok()?),
        height: u32::from_be_bytes(png[20..24].try_into().ok()?),
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "floored, and a scale of at most 1 keeps it within the u32 it came from"
)]
fn scaled(length: u32, scale: f64) -> u32 {
    (f64::from(length) * scale).floor() as u32
}

#[must_use]
fn fitted(size: Size) -> Size {
    let scale = (f64::from(THUMBNAIL_WIDTH) / f64::from(size.width))
        .min(f64::from(THUMBNAIL_HEIGHT) / f64::from(size.height))
        .min(1.0);
    Size {
        width: scaled(size.width, scale).max(1),
        height: scaled(size.height, scale).max(1),
    }
}

fn rsvg_convert() -> Command {
    let mut rsvg = child::command("rsvg-convert");
    rsvg.args(["--dpi-x", GDK_PIXBUF_SVG_DPI, "--dpi-y", GDK_PIXBUF_SVG_DPI]);
    rsvg
}

pub(super) async fn svg(path: &str) -> Option<Finished> {
    let mut natural = rsvg_convert();
    natural.arg(path);
    let drawn = child::run(natural).await.ok()?;
    let size = png_size(&drawn.stdout).filter(|_| drawn.succeeded)?;
    let fit = fitted(size);
    if fit == size {
        return Some(drawn);
    }
    let mut smaller = rsvg_convert();
    smaller.args([
        "-w",
        &fit.width.to_string(),
        "-h",
        &fit.height.to_string(),
        path,
    ]);
    child::run(smaller).await.ok()
}

fn mark_recently_shown(path: &Path) {
    fs::File::options()
        .append(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .ok();
}

async fn is_file(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|metadata| metadata.is_file())
}

#[derive(Default)]
pub(super) struct CacheLookup {
    pub found: Vec<(String, String)>,
    pub missing: Vec<Item>,
}

fn look_up(items: Vec<Item>) -> CacheLookup {
    let dir = cache_dir();
    let mut lookup = CacheLookup::default();
    for item in items {
        let path = dir.join(item.cache_name());
        if path.is_file() {
            mark_recently_shown(&path);
            let found = path.to_string_lossy().into_owned();
            lookup.found.push((item.id, found));
        } else {
            lookup.missing.push(item);
        }
    }
    lookup
}

pub(super) async fn cached(items: Vec<Item>) -> CacheLookup {
    tokio::task::spawn_blocking(move || look_up(items))
        .await
        .unwrap_or_default()
}

pub(super) async fn made(item: &Item) -> Option<PathBuf> {
    let dir = cache_dir();
    let path = dir.join(item.cache_name());
    let png = png_of(item).await?;
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let partial = dir.join(format!("{}.{}.tmp", item.cache_name(), process::id()));
    tokio::fs::write(&partial, png).await.ok()?;
    tokio::fs::rename(&partial, &path).await.ok()?;
    Some(path)
}
