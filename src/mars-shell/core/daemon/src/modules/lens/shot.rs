use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use thiserror::Error;
use tokio::fs;

use super::picture::{Picture, PictureError, PixelArea, whole};
use crate::hub::Hub;
use crate::modules::hypr::monitor;
use crate::modules::hypr::monitor::Monitor as HyprMonitor;
use crate::modules::hypr::socket::query;

const TEST_PICTURE: &str = "MARS_CORE_LENS_PICTURE";

#[derive(Debug, Error)]
pub(super) enum ShotError {
    #[error("Hyprland: {0}")]
    Monitors(io::Error),
    #[error("Hyprland has no monitor")]
    NoMonitor,
    #[error("grim: {0}")]
    Grim(io::Error),
    #[error("grim: {0}")]
    GrimFailed(String),
    #[error("{0}")]
    Picture(#[from] PictureError),
    #[error("keeping the shot: {0}")]
    Keep(io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub(super) struct Shot {
    pub picture: Arc<Picture>,
    pub output: String,
    pub width: f64,
    pub height: f64,
    pub path: PathBuf,
}

struct Monitor {
    name: String,
    scale: f64,
}

async fn focused_monitor() -> Result<Monitor, ShotError> {
    let monitors = HyprMonitor::all(&query("monitors").await.map_err(ShotError::Monitors)?);
    let chosen = monitor::focused_or_first(&monitors).ok_or(ShotError::NoMonitor)?;
    Ok(Monitor {
        name: chosen.name.clone(),
        scale: chosen.scale,
    })
}

async fn grim(hub: &Hub, output: &str, path: &Path) -> Result<Vec<u8>, ShotError> {
    let asked = hub.ask("capture.shot", json!({"output": output, "path": path}));
    match asked.await {
        Ok(Ok(_)) => fs::read(path).await.map_err(ShotError::Grim),
        Ok(Err(error)) => Err(ShotError::GrimFailed(error.msg)),
        Err(_) => Err(ShotError::GrimFailed("the capture module stopped".into())),
    }
}

async fn screen(hub: &Hub, path: &Path) -> Result<(Vec<u8>, Monitor), ShotError> {
    if let Some(test) = env::var_os(TEST_PICTURE).filter(|p| !p.is_empty()) {
        let bytes = fs::read(&test).await.map_err(ShotError::Grim)?;
        fs::write(path, &bytes).await.map_err(ShotError::Keep)?;
        let whole = Monitor {
            name: String::new(),
            scale: 1.0,
        };
        return Ok((bytes, whole));
    }
    let monitor = focused_monitor().await?;
    Ok((grim(hub, &monitor.name, path).await?, monitor))
}

pub(super) async fn take(hub: &Hub, path: &Path) -> Result<Shot, ShotError> {
    let (bytes, monitor) = screen(hub, path).await?;
    let picture = tokio::task::spawn_blocking(move || Picture::from_ppm(bytes))
        .await
        .map_err(|e| ShotError::Keep(io::Error::other(e)))??;
    Ok(Shot {
        width: (picture.width as f64 / monitor.scale).round(),
        height: (picture.height as f64 / monitor.scale).round(),
        picture: Arc::new(picture),
        output: monitor.name,
        path: path.to_path_buf(),
    })
}

impl Shot {
    #[must_use]
    pub(super) fn scale(&self) -> f64 {
        self.picture.width as f64 / self.width
    }

    #[must_use]
    pub(super) fn pixels_of(&self, area: Area) -> PixelArea {
        let scale = self.scale();
        let at = |v: f64| whole((v * scale).round());
        PixelArea {
            left: at(area.x),
            top: at(area.y),
            right: at(area.x + area.w),
            bottom: at(area.y + area.h),
        }
    }

    #[must_use]
    pub(super) fn crop(&self, area: Area) -> Picture {
        self.picture.crop(self.pixels_of(area))
    }

    #[must_use]
    pub(super) fn json(&self) -> Value {
        serde_json::json!({
            "path": self.path.to_string_lossy(),
            "output": self.output,
            "width": self.width,
            "height": self.height,
        })
    }
}
